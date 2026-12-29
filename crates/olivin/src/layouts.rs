//! The window's last layout and its named layouts, kept per vault.

use std::cell::Cell;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use gpui::WeakEntity;
use serde_json::{Value, json};

use super::*;
use crate::modal::{Modal, ModalChrome};
use crate::switcher::{CreateExtracted, DismissSwitcher, OpenMarked, SelectNext, SelectPrevious};

pub(super) struct GroupLayout {
    pub id: Option<GroupId>,
    pub share: f32,
    pub column: usize,
    pub height: f32,
    pub tabs: Vec<Target>,
    pub active: Option<usize>,
    /// How many of the first tabs are pinned; a file without the field has none.
    pub pinned: usize,
    /// Legacy workspaces can repeat a path accidentally. Only keep intentional copies.
    pub repeated_notes: bool,
    /// The tabs stand side by side, each with a vertical strip; a file without the field has one bar.
    pub side_by_side: bool,
}

struct Layout {
    nested: Option<Value>,
    groups: Vec<GroupLayout>,
    focused: usize,
    docked_note: Option<(usize, usize)>,
    sidebar_width: f32,
    links_width: f32,
    links_shown: bool,
    right_tab: settings::RightTab,
    docks: Docks,
}

fn index(value: &Value) -> Option<usize> {
    usize::try_from(value.as_u64()?).ok()
}

fn number(value: &Value) -> Option<f32> {
    let number = value.as_f64()? as f32;
    number.is_finite().then_some(number)
}

impl GroupLayout {
    fn decode(value: &Value, position: usize) -> Option<Self> {
        let share = number(value.get("share")?)?;
        let column = match value.get("column") {
            Some(value) => index(value)?,
            None => position,
        };
        let height = match value.get("height") {
            Some(value) => number(value)?,
            None => 1.,
        };
        let tabs: Vec<_> = value
            .get("tabs")?
            .as_array()?
            .iter()
            .map(|tab| match tab.as_str() {
                Some("graph") => Some(Target::Graph),
                Some(file) => VaultPath::new(file).map(Target::File),
                None if tab.get("terminal").is_some() => {
                    let id = index(tab.get("terminal")?).and_then(|id| u32::try_from(id).ok());
                    Some(id.map_or(Target::Empty, Target::Terminal))
                }
                None if tab.get("agent").is_some() => {
                    let id = tab.get("agent")?.as_str().filter(|id| !id.is_empty());
                    Some(id.map_or(Target::Empty, |id| Target::Agent(id.to_owned())))
                }
                None if tab.get("git").is_some() => {
                    // A bad target is skipped by build_groups without losing adjacent tabs or their positions.
                    Some(git::tab::GitTarget::from_layout(tab.get("git")?).map_or(Target::Empty, Target::Git))
                }
                None if tab.get("panel").is_some() => PanelKind::decode(tab.get("panel")?).map(Target::Panel),
                None => Some(Target::Web(tab.get("web")?.as_str()?.to_owned())),
            })
            .collect::<Option<_>>()?;
        let active = match value.get("active")? {
            Value::Null if tabs.is_empty() => None,
            // A tab that was not saved may have been counted: that is no reason to lose the others.
            value => Some(index(value)?.min(tabs.len().checked_sub(1)?)),
        };
        let pinned = value.get("pinned").and_then(index).unwrap_or_default().min(tabs.len());
        let side_by_side = value.get("side_by_side").and_then(Value::as_bool).unwrap_or(false);
        ((0. ..=1.).contains(&share) && (0. ..=1.).contains(&height)).then_some(Self {
            id: None,
            share,
            column,
            height,
            tabs,
            active,
            pinned,
            repeated_notes: value.get("repeated_notes").and_then(Value::as_bool).unwrap_or_default(),
            side_by_side,
        })
    }
}

impl Layout {
    fn decode(value: &Value) -> Option<Self> {
        let groups: Vec<_> = value
            .get("groups")?
            .as_array()?
            .iter()
            .enumerate()
            .map(|(position, group)| GroupLayout::decode(group, position))
            .collect::<Option<_>>()?;
        if groups.first()?.column != 0
            || groups.windows(2).any(|pair| {
                let [a, b] = pair else { return true };
                if a.column == b.column { a.share != b.share } else { a.column.checked_add(1) != Some(b.column) }
            })
        {
            return None;
        }
        let focused = index(value.get("focused")?).filter(|at| *at < groups.len())?;
        let width = |key| number(value.get(key)?).map(|width| width.max(settings::MIN_PANEL_WIDTH));
        let right_tab = settings::RightTab::from_name(value.get("right_tab")?.as_str()?)?;
        let mut docks = match value.get("docks") {
            Some(value) => Docks::decode(value)?,
            None => Docks::legacy(right_tab),
        };
        let centre: Vec<PanelKind> = groups
            .iter()
            .flat_map(|group| &group.tabs)
            .filter_map(|tab| match tab {
                Target::Panel(panel) => Some(*panel),
                _ => None,
            })
            .collect();
        docks.complete(&centre);
        if !docks.valid(centre.into_iter()) {
            return None;
        }
        Some(Self {
            groups,
            nested: value.get("nested_groups").cloned(),
            focused,
            docked_note: value
                .get("docked_note")
                .and_then(|value| Some((index(value.get("group")?)?, index(value.get("tab")?)?))),
            sidebar_width: width("sidebar_width")?,
            links_width: width("links_width")?,
            links_shown: value.get("links_shown")?.as_bool()?,
            right_tab,
            docks,
        })
    }

    fn group_ids(&self) -> Vec<Option<GroupId>> {
        self.groups.iter().map(|group| group.id).collect()
    }

    fn encode(self, previous: &Value, ids: Option<&[Option<GroupId>]>) -> Value {
        let mut layout = previous.as_object().cloned().unwrap_or_default();
        let mut old = layout.remove("groups").and_then(|value| value.as_array().cloned()).unwrap_or_default();
        let groups = self.groups.into_iter().enumerate().map(|(index, group)| {
            let tabs: Vec<_> = group
                .tabs
                .iter()
                .filter_map(|tab| match tab {
                    Target::File(path) => Some(json!(path.as_str())),
                    Target::Graph => Some(json!("graph")),
                    Target::Web(address) => Some(json!({ "web": address })),
                    Target::Panel(panel) => Some(json!({ "panel": panel.name() })),
                    Target::Terminal(id) => terminal_restore::encode_tab(*id),
                    Target::Empty | Target::Tasks(_) => None,
                    Target::Agent(id) => Some(json!({ "agent": id })),
                    Target::Git(target) => Some(json!({ "git": target })),
                })
                .collect();
            let existing = if let Some(ids) = ids {
                // Shared tab paths cannot tell two live groups apart.
                ids.iter().position(|id| id.is_some() && *id == group.id)
            } else {
                let overlaps = |group: &Value| {
                    group
                        .get("tabs")
                        .and_then(Value::as_array)
                        .is_some_and(|targets| targets.iter().any(|target| tabs.contains(target)))
                };
                Some(if old.get(index).is_some_and(overlaps) {
                    index
                } else {
                    old.iter().position(overlaps).unwrap_or(index)
                })
            };
            let mut value = existing
                .and_then(|index| old.get_mut(index))
                .and_then(|value| value.take().as_object().cloned())
                .unwrap_or_default();
            value.insert("tabs".into(), json!(tabs));
            if group.repeated_notes {
                value.insert("repeated_notes".into(), json!(true));
            } else {
                value.remove("repeated_notes");
            }
            value.insert("share".into(), json!(group.share));
            value.insert("column".into(), json!(group.column));
            value.insert("height".into(), json!(group.height));
            value.insert("active".into(), json!(group.active));
            if group.pinned > 0 {
                value.insert("pinned".into(), json!(group.pinned));
            } else {
                value.remove("pinned");
            }
            if group.side_by_side {
                value.insert("side_by_side".into(), json!(true));
            } else {
                value.remove("side_by_side");
            }
            Value::Object(value)
        });
        layout.insert("groups".into(), Value::Array(groups.collect()));
        layout.insert("focused".into(), json!(self.focused));
        if let Some((group, tab)) = self.docked_note {
            layout.insert("docked_note".into(), json!({ "group": group, "tab": tab }));
        } else {
            layout.remove("docked_note");
        }
        if let Some(nested) = self.nested {
            layout.insert("nested_groups".into(), nested);
        } else {
            layout.remove("nested_groups");
        }
        layout.insert("sidebar_width".into(), json!(self.sidebar_width));
        layout.insert("links_width".into(), json!(self.links_width));
        layout.insert("links_shown".into(), json!(self.links_shown));
        layout.insert("right_tab".into(), json!(self.right_tab.as_str()));
        if self.docks == Docks::legacy(self.right_tab) {
            layout.remove("docks");
        } else {
            layout.insert("docks".into(), self.docks.encode());
        }
        Value::Object(layout)
    }
}

struct LayoutFile {
    file: PathBuf,
    json: Value,
    generation: u64,
    dirty: bool,
    backup_broken: bool,
    written: Arc<Mutex<u64>>,
}

struct Write {
    file: PathBuf,
    json: Value,
    generation: u64,
    backup_broken: bool,
    written: Arc<Mutex<u64>>,
}

impl Write {
    fn run(self) -> io::Result<bool> {
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if *written >= self.generation {
            return Ok(false);
        }
        if let Some(folder) = self.file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let bytes = serde_json::to_vec_pretty(&self.json)?;
        let temporary = self.file.with_extension("json.tmp");
        std::fs::write(&temporary, bytes)
            .and_then(|()| {
                if self.backup_broken
                    && *written == 0
                    && let Err(error) = std::fs::rename(&self.file, self.file.with_extension("broken.json"))
                    && error.kind() != io::ErrorKind::NotFound
                {
                    return Err(error);
                }
                std::fs::rename(&temporary, &self.file)
            })
            .inspect_err(|_| {
                let _ = std::fs::remove_file(&temporary);
            })?;
        *written = self.generation;
        Ok(true)
    }
}

#[test]
fn a_failed_layout_backup_keeps_the_original_and_can_be_retried() {
    let dir = tempfile::tempdir().unwrap();
    let mut layout = LayoutFile::load(dir.path(), "workspace.json", |_| true);
    let backup = layout.file.with_extension("broken.json");
    std::fs::write(&layout.file, "broken").unwrap();
    std::fs::create_dir(&backup).unwrap();
    layout.backup_broken = true;
    layout.touch();
    let stale = layout.write().unwrap();
    layout.write().unwrap().run().unwrap_err();
    assert_eq!(std::fs::read_to_string(&layout.file).unwrap(), "broken");
    assert!(!layout.file.with_extension("json.tmp").exists());
    std::fs::remove_dir(&backup).unwrap();
    layout.json = Value::Bool(true);
    layout.touch();
    assert!(layout.write().unwrap().run().unwrap());
    assert!(!stale.run().unwrap());
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), "broken");
    assert_eq!(std::fs::read_to_string(&layout.file).unwrap(), "true");
}

#[test]
fn empty_layout_groups_have_no_active_tab_and_columns_cannot_skip_zero() {
    let group = serde_json::json!({"share":1.0, "tabs":[], "active":null, "column":1});
    assert_eq!(GroupLayout::decode(&group, 0).unwrap().active, None);
    assert!(Layout::decode(&serde_json::json!({"groups":[group]})).is_none());
}

impl LayoutFile {
    fn load(folder: &Path, filename: &str, valid: impl FnOnce(&Value) -> bool) -> Self {
        let file = folder.join(filename);
        let json = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .filter(valid)
            .unwrap_or_default();
        Self { file, json, generation: 0, dirty: false, backup_broken: false, written: Arc::new(Mutex::new(0)) }
    }

    fn touch(&mut self) {
        self.generation += 1;
        self.dirty = true;
    }

    fn write(&self) -> Option<Write> {
        self.dirty.then(|| Write {
            file: self.file.clone(),
            json: self.json.clone(),
            generation: self.generation,
            backup_broken: self.backup_broken,
            written: self.written.clone(),
        })
    }
}

pub(super) struct Layouts {
    last: LayoutFile,
    named: LayoutFile,
    last_ids: Option<Vec<Option<GroupId>>>,
    named_ids: HashMap<String, Vec<Option<GroupId>>>,
    capture: bool,
    pub(super) building: bool,
    pub(super) picker: Option<Entity<LayoutPicker>>,
    #[cfg(test)]
    builds: usize,
    #[cfg(test)]
    writes: usize,
}

impl Layouts {
    pub(super) fn skip_missing(&self, error: &olivin_vault::VaultError) -> bool {
        self.building && matches!(error, olivin_vault::VaultError::Io(error) if error.kind() == io::ErrorKind::NotFound)
    }

    pub(super) fn load(root: &Path) -> Self {
        let folder = root.join(".olivin");
        let last = LayoutFile::load(&folder, "workspace.json", |value| Layout::decode(value).is_some());
        let mut named =
            LayoutFile::load(&folder, "workspaces.json", |value| value.get("layouts").is_some_and(Value::is_object));
        if named.json.is_null() {
            named.backup_broken = true;
            named.json = json!({"layouts": {}});
        }
        Self {
            last,
            named,
            last_ids: None,
            named_ids: HashMap::new(),
            capture: false,
            building: false,
            picker: None,
            #[cfg(test)]
            builds: 0,
            #[cfg(test)]
            writes: 0,
        }
    }
}

fn relocate_layout(layout: &mut Value, from: &VaultPath, to: &VaultPath) -> bool {
    let Some(groups) = layout.get_mut("groups").and_then(Value::as_array_mut) else { return false };
    let mut changed = false;
    for group in groups {
        let Some(tabs) = group.get_mut("tabs").and_then(Value::as_array_mut) else { continue };
        for tab in tabs {
            let Some(name) = tab.as_str().filter(|name| *name != "graph") else { continue };
            let moved = if name == from.as_str() {
                Some(to.clone())
            } else {
                name.strip_prefix(from.as_str()).and_then(|rest| rest.strip_prefix('/')).and_then(|rest| to.join(rest))
            };
            if let Some(moved) = moved {
                *tab = json!(moved.as_str());
                changed = true;
            }
        }
    }
    changed
}

impl Workspace {
    fn capture_layout(&mut self) -> Layout {
        #[cfg(test)]
        {
            self.layouts.builds += 1;
        }
        self.current_layout()
    }

    fn current_layout(&self) -> Layout {
        let (groups, focused) = self.group_layout();
        let docked_note = self.docked_note_index().and_then(|index| {
            let docked = self.tabs.get(index)?;
            let group = self.groups.position(docked.group)?;
            let tab = self
                .tab_indexes(docked.group)
                .filter(|index| self.tabs.get(*index).is_some_and(|tab| Target::saved(&tab.target)))
                .position(|candidate| candidate == index)?;
            Some((group, tab))
        });
        Layout {
            groups,
            nested: self.groups.nested_layout(),
            focused,
            docked_note,
            sidebar_width: self.sidebar_width,
            links_width: self.links_width,
            links_shown: self.links_shown,
            right_tab: self.right_tab,
            docks: self.docks.clone(),
        }
    }

    pub(crate) fn restore_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(layout) = Layout::decode(&self.layouts.last.json)
            && let Some(ids) = self.apply_layout(layout, true, window, cx)
        {
            self.layouts.last_ids = Some(ids);
            // Opening the daily note in `new` can have armed the timer before restore.
            self.layouts.last.dirty = false;
            self.layouts.capture = false;
        }
    }

    /// Explicit launch paths replace the document tabs but keep the vault's panel arrangement.
    pub(crate) fn restore_panels(&mut self) {
        if let Some(mut layout) = Layout::decode(&self.layouts.last.json) {
            layout.docks.complete(&[]);
            self.apply_panels(layout.docks, layout.sidebar_width, layout.links_width, layout.links_shown);
        }
    }

    fn apply_panels(&mut self, docks: Docks, sidebar: f32, links: f32, shown: bool) {
        self.docks = docks;
        self.sidebar_width = sidebar;
        self.links_width = links;
        self.right_width_set = true;
        self.links_shown = shown;
        self.sync_right_tab();
    }

    fn apply_layout(
        &mut self,
        layout: Layout,
        startup: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Vec<Option<GroupId>>> {
        self.layouts.building = true;
        let docked = layout.docked_note.and_then(|(group, tab)| {
            let tabs = &layout.groups.get(group)?.tabs;
            let target = tabs.get(tab)?.clone();
            let Target::File(path) = &target else { return None };
            if path.kind() != FileKind::Note {
                return None;
            }
            let occurrence = tabs.iter().take(tab).filter(|candidate| **candidate == target).count();
            Some((group, target, occurrence))
        });
        let applied = self.build_groups(layout.groups, layout.focused, startup, window, cx);
        if let Some(ids) = &applied {
            self.release_dock();
            self.groups.restore_nested(layout.nested, ids);
            if let Some((group, target, occurrence)) = docked
                && let Some(Some(id)) = ids.get(group)
            {
                self.restore_docked_note(*id, &target, occurrence, window, cx);
            }
        }
        self.apply_panels(layout.docks, layout.sidebar_width, layout.links_width, layout.links_shown);
        self.update_active(window, cx);
        self.layouts.building = false;
        applied
    }

    pub(super) fn layout_changed(&mut self, cx: &mut Context<Self>) {
        if !self.layouts.building {
            self.layouts.capture = true;
            self.queue_last_layout(cx);
        }
    }

    fn queue_last_layout(&mut self, cx: &mut Context<Self>) {
        self.layouts.last.touch();
        let generation = self.layouts.last.generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AUTOSAVE).await;
            let write = this.update(cx, |this, _| {
                (this.layouts.last.generation == generation).then(|| this.last_layout_write()).flatten()
            });
            let Some(write) = write.ok().flatten() else { return };
            let result = cx.background_executor().spawn(async move { write.run() }).await;
            this.update(cx, |this, cx| this.layout_written(false, generation, result, cx)).ok();
        })
        .detach();
    }

    fn capture_last_layout(&mut self) {
        let layout = self.capture_layout();
        let ids = layout.group_ids();
        self.layouts.last.json = layout.encode(&self.layouts.last.json, self.layouts.last_ids.as_deref());
        self.layouts.last_ids = Some(ids);
        self.layouts.capture = false;
    }

    fn last_layout_write(&mut self) -> Option<Write> {
        if self.layouts.capture {
            self.capture_last_layout();
        }
        self.layouts.last.write()
    }

    fn write_named_layouts(&mut self, cx: &mut Context<Self>) {
        self.layouts.named.touch();
        let Some(write) = self.layouts.named.write() else { return };
        let generation = write.generation;
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { write.run() }).await;
            this.update(cx, |this, cx| this.layout_written(true, generation, result, cx)).ok();
        })
        .detach();
    }

    fn layout_written(&mut self, named: bool, generation: u64, result: io::Result<bool>, cx: &mut Context<Self>) {
        let file = if named { &mut self.layouts.named } else { &mut self.layouts.last };
        match result {
            Ok(_wrote) => {
                file.dirty &= file.generation != generation;
                #[cfg(test)]
                {
                    self.layouts.writes += usize::from(_wrote);
                }
            }
            Err(error) => self.report(format!("cannot save layout: {error}"), cx),
        }
    }

    pub(super) fn flush_layouts(&mut self, cx: &mut Context<Self>) {
        for (named, write) in [(false, self.last_layout_write()), (true, self.layouts.named.write())] {
            if let Some(write) = write {
                let generation = write.generation;
                let executor = cx.background_executor();
                let result = executor.block(executor.spawn(async move { write.run() }));
                self.layout_written(named, generation, result, cx);
            }
        }
    }

    pub(super) fn layouts_follow(&mut self, from: &VaultPath, to: &VaultPath, cx: &mut Context<Self>) {
        let last_moved = relocate_layout(&mut self.layouts.last.json, from, to);
        if self.tabs.iter().any(|tab| tab.path().is_some_and(|path| below(path, to))) {
            self.layout_changed(cx);
        } else if last_moved {
            self.queue_last_layout(cx);
        }
        if let Some(layouts) = self.layouts.named.json.get_mut("layouts").and_then(Value::as_object_mut) {
            let mut changed = false;
            for layout in layouts.values_mut() {
                changed |= relocate_layout(layout, from, to);
            }
            if changed {
                self.write_named_layouts(cx);
            }
        }
    }

    fn layout_names(&self) -> Vec<String> {
        let mut names: Vec<_> = self
            .layouts
            .named
            .json
            .get("layouts")
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(|map| map.keys().cloned())
            .collect();
        names.sort_unstable();
        names
    }

    pub(super) fn manage_layouts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_modal(window, cx);
        let names = self.layout_names();
        let picker = cx.new(|cx| LayoutPicker::new(names, cx));
        cx.subscribe_in(&picker, window, |this, _, event, window, cx| this.layout_event(event, window, cx)).detach();
        window.focus(&picker.read(cx).modal.focus_handle(cx));
        self.layouts.picker = Some(picker);
        cx.notify();
    }

    fn layout_event(&mut self, event: &PickerEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            PickerEvent::Dismiss => self.dismiss_modal(window, cx),
            PickerEvent::None => {}
            PickerEvent::Load(name) => {
                let Some(layout) =
                    self.layouts.named.json.get("layouts").and_then(|map| map.get(name)).and_then(Layout::decode)
                else {
                    self.report(format!("cannot read layout \"{name}\""), cx);
                    return;
                };
                if !self.save_before_leaving(cx) || self.tabs.iter().any(|tab| tab.save.dirty) {
                    self.dismiss_modal(window, cx);
                    return;
                }
                self.dismiss_modal(window, cx);
                if let Some(ids) = self.apply_layout(layout, false, window, cx) {
                    self.layouts.named_ids.insert(name.clone(), ids);
                    self.layouts.last_ids = None;
                    self.capture_last_layout();
                    self.queue_last_layout(cx);
                }
            }
            PickerEvent::Save(name) => {
                let layout = self.capture_layout();
                if let Some(layouts) = self.layouts.named.json.get_mut("layouts").and_then(Value::as_object_mut) {
                    let ids = layout.group_ids();
                    let old = layouts.entry(name.clone()).or_insert(Value::Null);
                    *old = layout.encode(old, self.layouts.named_ids.get(name).map(Vec::as_slice));
                    self.layouts.named_ids.insert(name.clone(), ids);
                    self.write_named_layouts(cx);
                    self.refresh_layout_picker(cx);
                }
            }
            PickerEvent::Delete(name) => {
                let removed = self
                    .layouts
                    .named
                    .json
                    .get_mut("layouts")
                    .and_then(Value::as_object_mut)
                    .and_then(|map| map.remove(name));
                if removed.is_some() {
                    self.layouts.named_ids.remove(name);
                    self.write_named_layouts(cx);
                    self.refresh_layout_picker(cx);
                }
            }
        }
    }

    fn refresh_layout_picker(&self, cx: &mut Context<Self>) {
        if let Some(picker) = &self.layouts.picker {
            let names = self.layout_names();
            picker.update(cx, |picker, cx| {
                picker.names = names;
                picker.refresh(cx);
            });
        }
    }

    #[cfg(test)]
    pub(crate) fn layout_for_test(&self) -> Value {
        self.current_layout().encode(&Value::Null, None)
    }

    #[cfg(test)]
    pub(crate) fn layout_names_for_test(&self, cx: &App) -> Option<Vec<String>> {
        let picker = self.layouts.picker.as_ref()?.read(cx);
        Some(
            picker
                .modal
                .rows()
                .iter()
                .filter_map(|row| match &row.action {
                    PickerEvent::Load(name) => Some(name.clone()),
                    _ => None,
                })
                .collect(),
        )
    }

    #[cfg(test)]
    pub(crate) fn layout_counts_for_test(&self) -> (usize, usize) {
        (self.layouts.builds, self.layouts.writes)
    }
}

#[derive(Clone)]
enum PickerEvent {
    Load(String),
    Save(String),
    Delete(String),
    Dismiss,
    None,
}

struct QueryChanged(String);

struct Row {
    action: PickerEvent,
    owner: WeakEntity<LayoutPicker>,
    marked: Cell<bool>,
}

pub(super) struct LayoutPicker {
    modal: Modal<Row>,
    names: Vec<String>,
}

impl EventEmitter<PickerEvent> for LayoutPicker {}
impl EventEmitter<QueryChanged> for LayoutPicker {}

impl LayoutPicker {
    fn new(names: Vec<String>, cx: &mut Context<Self>) -> Self {
        let modal = Modal::new("Name of a layout…", QueryChanged, cx);
        cx.subscribe(&cx.entity(), |this, _, event: &QueryChanged, cx| this.set_rows(&event.0, cx)).detach();
        let mut picker = Self { modal, names };
        picker.set_rows("", cx);
        picker
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.set_rows(&self.modal.query(cx), cx);
    }

    fn set_rows(&mut self, query: &str, cx: &mut Context<Self>) {
        let name = query.trim();
        let exact = self.names.iter().any(|row| row == name);
        let save = !name.is_empty() && !exact;
        let query = name.to_lowercase();
        let matching =
            self.names.iter().filter(|row| if exact { *row == name } else { row.to_lowercase().contains(&query) });
        let actions = save
            .then(|| PickerEvent::Save(name.to_owned()))
            .into_iter()
            .chain(matching.cloned().map(PickerEvent::Load));
        let mut rows: Vec<_> = actions
            .enumerate()
            .map(|(index, action)| Row { action, owner: cx.weak_entity(), marked: Cell::new(index == 0) })
            .collect();
        if rows.is_empty() {
            rows.push(Row { action: PickerEvent::None, owner: cx.weak_entity(), marked: Cell::new(false) });
        }
        self.modal.set_rows(rows, cx);
    }

    fn navigate(&mut self, next: bool, cx: &mut Context<Self>) {
        if let Some(row) = self.modal.selected() {
            row.marked.set(false);
        }
        self.modal.navigate(next, cx);
        if let Some(row) = self.modal.selected() {
            row.marked.set(true);
        }
    }
}

fn choose(row: &Row) -> PickerEvent {
    row.action.clone()
}

fn content(line: Stateful<Div>, row: &Row, colors: &Theme) -> Stateful<Div> {
    match &row.action {
        PickerEvent::Load(name) => {
            let delete = PickerEvent::Delete(name.clone());
            let owner = row.owner.clone();
            let button = named(div(), format!("layout-delete-{name}"))
                .size(px(22.))
                .flex_none()
                .flex()
                .justify_center()
                .items_center()
                .rounded(RADIUS_S)
                .text_color(colors.text_muted)
                .hover(|style| style.text_color(colors.text).bg(colors.surface))
                .tooltip(olivin_ui::tooltip("Delete layout"))
                .when(!row.marked.get(), |button| button.opacity(0.).group_hover("layout-row", |s| s.opacity(1.)))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    owner.update(cx, |_, cx| cx.emit(delete.clone())).ok();
                })
                .child(olivin_ui::icon(IconName::Close));
            line.group("layout-row").child(div().flex_1().min_w_0().truncate().child(name.clone())).child(button)
        }
        PickerEvent::Save(name) => line
            .child(olivin_ui::icon(IconName::Save).text_color(colors.text_muted))
            .child(div().truncate().child(format!("Save the layout as \"{name}\""))),
        _ => line.cursor_default().bg(colors.background).text_color(colors.text_faint).child("No layouts"),
    }
}

impl Render for LayoutPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let separator = if cfg!(target_os = "macos") { "" } else { "+" };
        let save_key = palette::key_chips("secondary-enter").join(separator);
        self.modal
            .render_with(
                ModalChrome {
                    name: "layouts",
                    footer: vec![format!("↵ to load · {save_key} to save over it")],
                    question: None,
                },
                choose,
                content,
                window,
                cx,
            )
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.navigate(true, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.navigate(false, cx)))
            .on_action(cx.listener(|this, _: &OpenMarked, _, cx| {
                if let Some(row) = this.modal.selected() {
                    cx.emit(choose(row));
                }
            }))
            .on_action(cx.listener(|this, _: &CreateExtracted, _, cx| {
                if let Some(Row { action: PickerEvent::Load(name), .. }) = this.modal.selected() {
                    cx.emit(PickerEvent::Save(name.clone()));
                }
            }))
            .on_action(cx.listener(|_, _: &DismissSwitcher, _, cx| cx.emit(PickerEvent::Dismiss)))
    }
}
