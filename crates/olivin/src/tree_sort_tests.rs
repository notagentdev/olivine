use std::collections::HashSet;
use std::fs::{self, File};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use gpui::{Entity, TestAppContext, VisualTestContext};
use olivin_vault::{Entry, Times, Vault, VaultEvent};

use crate::settings;
use crate::sidebar::Sidebar;
use crate::tree::Tree;
use crate::tree_sort::{SortState, TimesByPath, TreeSort};
use crate::ui_tests::{Fixture, bounds, click, disk, opening, path, repaint, rows, selector, start, workspace};
use crate::workspace::Workspace;

const ORDERS: [(TreeSort, [&str; 4]); 6] = [
    (TreeSort::Name, ["0", "A", "a", "B"]),
    (TreeSort::NameDesc, ["B", "a", "A", "0"]),
    (TreeSort::Modified, ["B", "A", "a", "0"]),
    (TreeSort::ModifiedAsc, ["A", "a", "B", "0"]),
    (TreeSort::Created, ["A", "a", "B", "0"]),
    (TreeSort::CreatedAsc, ["B", "A", "a", "0"]),
];

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

fn example_times(name: &str) -> Times {
    match name {
        "A" | "a" => Times { modified: Some(at(10)), created: Some(at(20)) },
        "B" => Times { modified: Some(at(20)), created: Some(at(10)) },
        _ => Times::default(),
    }
}

#[test]
fn each_file_comparison_handles_ties_and_missing_times() {
    let times: TimesByPath = ["A", "a", "B", "0"].into_iter().map(|name| (path(name), example_times(name))).collect();
    for (sort, expected) in ORDERS {
        for (index, a) in expected.iter().enumerate() {
            for (other, b) in expected.iter().enumerate() {
                let a_lower = a.to_lowercase();
                let b_lower = b.to_lowercase();
                assert_eq!(
                    sort.compare(
                        (sort.timestamp(&path(a), &times), (&a_lower, a)),
                        (sort.timestamp(&path(b), &times), (&b_lower, b)),
                    ),
                    index.cmp(&other),
                    "{sort:?}: {a} versus {b}",
                );
            }
        }
    }
}

#[test]
fn every_folder_sorts_its_files_independently_of_its_folders() {
    let mut entries = Vec::new();
    let mut times = TimesByPath::new();
    let mut expanded = HashSet::new();
    for folder in [None, Some(path("middle")), Some(path("middle/deep"))] {
        let child = |name: &str| folder.as_ref().map_or_else(|| path(name), |folder| folder.join(name).unwrap());
        for name in ["Z-folder", "a-folder"] {
            entries.push(Entry { path: child(name), is_dir: true });
        }
        for name in ["a", "B", "0", "A"] {
            let path = child(&format!("{name}.md"));
            times.insert(path.clone(), example_times(name));
            entries.push(Entry { path, is_dir: false });
        }
        if let Some(folder) = folder {
            expanded.insert(folder.clone());
            entries.push(Entry { path: folder, is_dir: true });
        }
    }

    for (sort, order) in ORDERS {
        let tree = Tree::new(&entries, sort, &times);
        let rows = tree.rows(&expanded);
        let expected = [
            vec![(0, "a-folder"), (0, "middle")],
            vec![(1, "a-folder"), (1, "deep"), (2, "a-folder"), (2, "Z-folder")],
            order.map(|name| (2, name)).to_vec(),
            vec![(1, "Z-folder")],
            order.map(|name| (1, name)).to_vec(),
            vec![(0, "Z-folder")],
            order.map(|name| (0, name)).to_vec(),
        ]
        .concat();
        assert_eq!(rows.iter().map(|row| (row.depth, row.name)).collect::<Vec<_>>(), expected, "{sort:?}");
    }
}

#[test]
fn a_later_batch_supersedes_only_the_paths_it_reads() {
    let mut sort = SortState::default();
    sort.requested = TreeSort::Modified;
    let a = path("A.md");
    let b = path("B.md");
    let old = sort.request(&[a.clone(), b.clone()]);
    let new = sort.request(std::slice::from_ref(&a));
    assert!(!sort.receive(new, [(a.clone(), example_times("A"))].into()));
    assert_eq!(sort.applied, TreeSort::Name);
    assert!(sort.times.is_empty());
    assert!(sort.receive(old, [(a.clone(), Times::default()), (b.clone(), example_times("B"))].into()));
    assert_eq!(sort.times, [(a.clone(), example_times("A")), (b.clone(), example_times("B"))].into());
    let deleted = sort.request(std::slice::from_ref(&b));
    sort.remove(&b);
    assert!(!sort.receive(deleted, [(b, example_times("B"))].into()));
    assert_eq!(sort.times, [(a, example_times("A"))].into());
}

#[test]
fn settings_round_trip_all_orders_and_default_on_unknown_orders() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("settings.json");
    for (sort, key, _) in TreeSort::options() {
        fs::write(&file, serde_json::json!({"tree_sort": key}).to_string()).unwrap();
        let settings = settings::load_from(&file);
        assert_eq!(settings.tree_sort, sort);
        settings::save_to(&file, &settings).unwrap();
        assert_eq!(settings_json(&file)["tree_sort"], key);
    }
    fs::write(&file, r#"{"tree_sort":"size"}"#).unwrap();
    assert_eq!(settings::load_from(&file).tree_sort, TreeSort::Name);
}

fn settings_json(file: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
}

fn set_modified(fixture: &Fixture, name: &str, seconds: u64) {
    File::options().write(true).open(path(name).to_fs(&fixture.root)).unwrap().set_modified(at(seconds)).unwrap();
}

fn two_notes() -> Fixture {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    set_modified(&fixture, "a.md", 10);
    set_modified(&fixture, "b.md", 20);
    fixture
}

fn sidebar(cx: &TestAppContext, ws: &Entity<Workspace>) -> Entity<Sidebar> {
    cx.read(|app| ws.read(app).sidebar_for_test().clone())
}

fn menu_open(cx: &TestAppContext, sidebar: &Entity<Sidebar>) -> bool {
    cx.read(|app| sidebar.read(app).sort_for_test().1)
}

fn control_read(cx: &mut VisualTestContext, sidebar: &Entity<Sidebar>) -> async_channel::Sender<()> {
    cx.update(|_, app| sidebar.update(app, |sidebar, _| sidebar.hold_sort_read_for_test()))
}

fn load_settings(cx: &mut VisualTestContext, ws: &Entity<Workspace>, file: &Path) {
    cx.update(|_, app| ws.update(app, |ws, cx| ws.set_settings_file(file.to_owned(), cx)));
    repaint(cx);
}

fn click_modified(cx: &mut VisualTestContext) {
    click(cx, "tree-sort");
    repaint(cx);
    click(cx, "tree-sort-modified");
    repaint(cx);
}

#[gpui::test]
fn the_menu_applies_and_remembers_the_selected_sort(cx: &mut TestAppContext) {
    let fixture = two_notes();
    let file = fixture.dir.path().join("settings.json");
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    load_settings(cx, &ws, &file);
    let view = sidebar(cx, &ws);
    assert_eq!(rows(cx, &ws), ["a.md", "b.md"]);
    let trace = cx.read(|app| view.read(app).sort_for_test().2);
    assert!(trace.lock().unwrap().paths.is_empty());

    let button = bounds(cx, "tree-sort");
    assert!(bounds(cx, "Graph").right() <= button.left());
    assert!(button.right() <= bounds(cx, "Collapse all").left());
    click(cx, "tree-sort");
    repaint(cx);
    assert!(menu_open(cx, &view));
    assert!(bounds(cx, "tree-sort-menu").top() >= button.bottom());
    for (_, key, _) in TreeSort::options() {
        let item = bounds(cx, &format!("tree-sort-{key}"));
        let check = cx.debug_bounds(selector(&format!("tree-sort-check-{key}")));
        if key == "name" {
            assert!(check.unwrap().center().x > item.center().x);
        } else {
            assert!(check.is_none(), "unexpected check for {key}");
        }
    }

    let resume = control_read(cx, &view);
    click(cx, "tree-sort-modified");
    repaint(cx);
    assert!(!menu_open(cx, &view));
    assert_eq!(rows(cx, &ws), ["a.md", "b.md"], "the old order is visible while reading");
    assert_eq!(settings_json(&file)["tree_sort"], "modified");
    resume.try_send(()).unwrap();
    repaint(cx);
    assert_eq!(rows(cx, &ws), ["b.md", "a.md"]);
    assert_eq!(trace.lock().unwrap().paths, [path("a.md"), path("b.md")]);

    click(cx, "tree-sort");
    repaint(cx);
    assert!(cx.debug_bounds("tree-sort-check-modified").is_some());
    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert!(!menu_open(cx, &view));

    click(cx, "tree-sort");
    repaint(cx);
    assert!(menu_open(cx, &view));
    click(cx, "Collapse all");
    assert!(!menu_open(cx, &view));

    // Root::with uses a test registry and no global settings. Point the
    // reopened workspace at the same file the initial one wrote.
    click(cx, "Close vault");
    click(cx, &format!("vault {}", fixture.root.display()));
    let reopened = workspace(cx, &root);
    assert_ne!(ws, reopened);
    load_settings(cx, &reopened, &file);
    assert_eq!(rows(cx, &reopened), ["b.md", "a.md"]);
}

#[gpui::test]
fn saving_queries_only_the_saved_note_and_removing_a_file_forgets_its_time(cx: &mut TestAppContext) {
    let fixture = two_notes();
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let view = sidebar(cx, &ws);
    click_modified(cx);
    assert_eq!(rows(cx, &ws), ["b.md", "a.md"]);
    let trace = cx.read(|app| view.read(app).sort_for_test().2);
    trace.lock().unwrap().paths.clear();

    click(cx, "row-1");
    cx.simulate_input("more");
    let resume = control_read(cx, &view);
    cx.simulate_keystrokes("secondary-s");
    assert_ne!(disk(&fixture, "a.md"), "one");
    assert_eq!(rows(cx, &ws), ["b.md", "a.md"]);
    set_modified(&fixture, "a.md", 30);
    resume.try_send(()).unwrap();
    repaint(cx);
    assert_eq!(rows(cx, &ws), ["a.md", "b.md"]);
    assert_eq!(trace.lock().unwrap().paths, [path("a.md")]);

    fs::remove_file(fixture.root.join("b.md")).unwrap();
    cx.update(|_, app| ws.update(app, |ws, cx| ws.apply_events_for_test(vec![VaultEvent::Removed(path("b.md"))], cx)));
    repaint(cx);
    assert_eq!(rows(cx, &ws), ["a.md"]);
    cx.read(|app| assert!(!view.read(app).sort_for_test().0.times.contains_key(&path("b.md"))));
    assert_eq!(trace.lock().unwrap().paths, [path("a.md")]);
}

#[gpui::test]
fn a_read_finishing_after_close_cannot_reorder_either_vault(cx: &mut TestAppContext) {
    let first = two_notes();
    let second = Fixture::new(&[("a.md", "another vault"), ("b.md", "another file")]);
    let (root, cx) = start(cx, &second, opening(&first));
    let old_ws = workspace(cx, &root);
    let old_view = sidebar(cx, &old_ws);
    let resume = control_read(cx, &old_view);
    click_modified(cx);
    cx.read(|app| assert!(old_view.read(app).sort_for_test().0.pending_for_test()));

    click(cx, "Close vault");
    click(cx, &format!("vault {}", second.root.display()));
    repaint(cx);
    let new_ws = workspace(cx, &root);
    assert_ne!(old_ws, new_ws);

    resume.try_send(()).unwrap();
    repaint(cx);
    assert_eq!(rows(cx, &old_ws), ["a.md", "b.md"]);
    assert_eq!(rows(cx, &new_ws), ["a.md", "b.md"]);
    let new_view = sidebar(cx, &new_ws);
    cx.read(|app| {
        let (old, _, trace) = old_view.read(app).sort_for_test();
        assert_eq!(trace.lock().unwrap().paths, [path("a.md"), path("b.md")]);
        assert!(!old.pending_for_test());
        assert!(old.times.is_empty());
        assert!(new_view.read(app).sort_for_test().0.times.is_empty());
    });
}

#[gpui::test]
#[ignore = "writes 10,000 notes before measuring"]
fn sort_10000_notes_benchmark(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    for i in 0..10_000 {
        fs::write(fixture.root.join(format!("note{i:05}.md")), "").unwrap();
    }
    let entries = Vault::open(&fixture.root).unwrap().scan().unwrap();
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let view = sidebar(cx, &ws);
    let resume = control_read(cx, &view);
    let held = cx.update(|_, app| {
        view.update(app, |view, cx| {
            let started = Instant::now();
            view.set_sort(TreeSort::Modified, &fixture.root, cx);
            started.elapsed()
        })
    });
    repaint(cx);
    cx.read(|app| assert!(view.read(app).sort_for_test().0.pending_for_test()));
    resume.try_send(()).unwrap();
    repaint(cx);
    cx.read(|app| {
        let (sort, _, trace) = view.read(app).sort_for_test();
        assert_eq!(sort.applied, TreeSort::Modified);
        let trace = trace.lock().unwrap();
        assert_eq!(trace.paths.len(), 10_000);
        println!("10,000 timestamp questions: {:?} off thread; UI enqueue: {held:?}", trace.elapsed);
        let no_times = TimesByPath::new();
        for (order, times) in [(TreeSort::Name, &no_times), (TreeSort::Modified, &sort.times)] {
            let started = Instant::now();
            let tree = Tree::new(&entries, order, times);
            println!("Tree::new {order:?}: {:?}", started.elapsed());
            assert_eq!(tree.rows(&HashSet::new()).len(), 10_000);
        }
    });
}
