//! The `.base` file as data: read from YAML and written back.
//!
//! A base is YAML with five keys this model knows — `filters`, `formulas`, `properties`, `summaries`
//! and `views` — plus whatever a newer Obsidian or a plugin adds. Every key the model does not know
//! keeps its value and is written back after the known keys of its mapping, so a file edited here
//! stays intact for other tools. **YAML comments are not kept**: a written file has none.
//!
//! Expressions are text here: `expr` parses them, this model does not.

use std::fmt;

use saphyr::{LoadableYamlNode, MappingOwned, ScalarOwned, Yaml, YamlEmitter, YamlOwned};

/// Why a text is not a base, and where: `place` reads like `views[1].groupBy.direction`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelError {
    pub place: String,
    pub message: String,
}

impl ModelError {
    fn new(place: impl Into<String>, message: impl Into<String>) -> Self {
        Self { place: place.into(), message: message.into() }
    }
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.place, self.message)
    }
}

impl std::error::Error for ModelError {}

/// A `.base` file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BaseFile {
    /// The filters of every view.
    pub filters: Option<Filter>,
    /// Name and expression, in file order.
    pub formulas: Vec<(String, String)>,
    /// Property name and its settings, in file order.
    pub properties: Vec<(String, Property)>,
    /// Name and expression of the summary formulas, in file order.
    pub summaries: Vec<(String, String)>,
    pub views: Vec<View>,
    /// Keys this model does not know, in file order, with their values.
    pub extra: Vec<(String, YamlOwned)>,
}

/// A filter: one expression, or `and`, `or`, `not` over a list of filters.
#[derive(Clone, Debug, PartialEq)]
pub enum Filter {
    Expr(String),
    And(Vec<Filter>),
    Or(Vec<Filter>),
    Not(Vec<Filter>),
}

/// The settings of one property; `displayName` is the column header of a table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Property {
    pub display_name: Option<String>,
    /// Keys this model does not know, in file order, with their values.
    pub extra: Vec<(String, YamlOwned)>,
}

/// One view: a layout and what it shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// `table`, `cards`, `list`, `kanban`, `map`, or a layout a plugin adds.
    pub kind: Option<String>,
    pub name: Option<String>,
    pub limit: Option<u32>,
    pub filters: Option<Filter>,
    pub group_by: Option<Sort>,
    /// The groups to show, in this order; `None` is the group of the files without a value.
    /// `None` for the whole field means every value gets a group.
    pub group_order: Option<Vec<Option<String>>>,
    /// The sort keys, the first one first.
    pub sort: Vec<Sort>,
    /// The properties shown, in order.
    pub order: Vec<String>,
    /// Property and the name of the summary shown under it.
    pub summaries: Vec<(String, String)>,
    /// Keys this model does not know, in file order, with their values: the layouts keep their
    /// own settings here (`rowHeight`, `cardSize`, …).
    pub extra: Vec<(String, YamlOwned)>,
}

/// A property and the direction it is ordered in: an entry of `sort`, or a `groupBy`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sort {
    pub property: String,
    pub direction: Direction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Asc,
    Desc,
}

impl Direction {
    fn read(value: &YamlOwned, place: &str) -> Result<Self, ModelError> {
        match value.as_str() {
            Some("ASC") => Ok(Self::Asc),
            Some("DESC") => Ok(Self::Desc),
            _ => Err(ModelError::new(place, "a direction is ASC or DESC")),
        }
    }

    fn text(self) -> &'static str {
        match self {
            Self::Asc => "ASC",
            Self::Desc => "DESC",
        }
    }
}

impl BaseFile {
    /// Reads a `.base` file. Empty text, and a text of only comments, is a base with no filter and
    /// no view. A file that is not a base is an error that names the place, never an empty base.
    pub fn parse(text: &str) -> Result<Self, ModelError> {
        let documents =
            YamlOwned::load_from_str(text).map_err(|error| ModelError::new("the file", error.to_string()))?;
        let mut base = Self::default();
        let document = documents.into_iter().next().unwrap_or(YamlOwned::Value(ScalarOwned::Null));
        let fields = match document {
            YamlOwned::Mapping(fields) => fields,
            YamlOwned::Value(ScalarOwned::Null) => return Ok(base),
            _ => return Err(ModelError::new("the file", "a base is a mapping")),
        };
        for (key, value) in &fields {
            let field = as_text(key, "the file")?;
            match field.as_str() {
                "filters" => base.filters = optional(value, filter, &field)?,
                "formulas" => base.formulas = optional(value, text_map, &field)?.unwrap_or_default(),
                "properties" => base.properties = optional(value, properties, &field)?.unwrap_or_default(),
                "summaries" => base.summaries = optional(value, text_map, &field)?.unwrap_or_default(),
                "views" => base.views = optional(value, views, &field)?.unwrap_or_default(),
                _ => base.extra.push((field.clone(), value.clone())),
            }
        }
        Ok(base)
    }

    /// Writes the file: the five known keys in order, then the unknown ones. A text is quoted only
    /// where YAML needs it. Comments of the text this came from are gone.
    pub fn to_yaml(&self) -> String {
        let node = self.to_node();
        let mut text = String::new();
        let _ = YamlEmitter::new(&mut text).dump(&Yaml::from(&node));
        let mut out = text.strip_prefix("---\n").unwrap_or(&text).to_string();
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out
    }

    pub fn formula(&self, name: &str) -> Option<&str> {
        self.formulas.iter().find(|(key, _)| key == name).map(|(_, expression)| expression.as_str())
    }

    pub fn property(&self, name: &str) -> Option<&Property> {
        self.properties.iter().find(|(key, _)| key == name).map(|(_, property)| property)
    }

    /// The name a table shows for a property: its `displayName`, else nothing.
    pub fn display_name(&self, name: &str) -> Option<&str> {
        self.property(name).and_then(|property| property.display_name.as_deref())
    }

    pub fn add_view(&mut self, view: View) -> Result<(), ModelError> {
        if let Some(name) = &view.name
            && self.name_taken(name, None)
        {
            return Err(duplicate_name(name));
        }
        self.views.push(view);
        Ok(())
    }

    pub fn rename_view(&mut self, index: usize, name: &str) -> Result<(), ModelError> {
        if self.name_taken(name, Some(index)) {
            return Err(duplicate_name(name));
        }
        self.view_at_mut(index)?.name = Some(name.to_string());
        Ok(())
    }

    pub fn remove_view(&mut self, index: usize) -> Option<View> {
        if index < self.views.len() { Some(self.views.remove(index)) } else { None }
    }

    pub fn move_view(&mut self, from: usize, to: usize) -> Result<(), ModelError> {
        if from >= self.views.len() {
            return Err(ModelError::new(format!("views[{from}]"), "there is no such view"));
        }
        let view = self.views.remove(from);
        self.views.insert(to.min(self.views.len()), view);
        Ok(())
    }

    /// Adds a copy of the view at `index` under `name`.
    pub fn copy_view(&mut self, index: usize, name: &str) -> Result<(), ModelError> {
        let mut view = self.view_at(index)?.clone();
        view.name = Some(name.to_string());
        self.add_view(view)
    }

    pub fn add_formula(&mut self, name: &str, expression: &str) -> Result<(), ModelError> {
        add_entry(&mut self.formulas, name, expression, "formulas")
    }

    /// Removes a formula. What refers to it keeps the reference: a formula may be added back.
    pub fn remove_formula(&mut self, name: &str) {
        remove_entry(&mut self.formulas, name);
    }

    /// Renames a formula and every `formula.<old>` that reads it: in `order`, `sort`, `groupBy`,
    /// `summaries` of every view, and in `properties`.
    pub fn rename_formula(&mut self, old: &str, new: &str) -> Result<(), ModelError> {
        rename_entry(&mut self.formulas, old, new, "formulas")?;
        let was = format!("formula.{old}");
        let now = format!("formula.{new}");
        for view in &mut self.views {
            view.order.iter_mut().for_each(|property| rename_reference(property, &was, &now));
            view.sort.iter_mut().for_each(|sort| rename_reference(&mut sort.property, &was, &now));
            if let Some(group) = &mut view.group_by {
                rename_reference(&mut group.property, &was, &now);
            }
            view.summaries.iter_mut().for_each(|(property, _)| rename_reference(property, &was, &now));
        }
        self.properties.iter_mut().for_each(|(property, _)| rename_reference(property, &was, &now));
        Ok(())
    }

    /// Sets the name a table shows for `property`, and adds the property if the file has none.
    pub fn set_display_name(&mut self, property: &str, name: &str) {
        match self.properties.iter_mut().find(|(key, _)| key == property) {
            Some((_, settings)) => settings.display_name = Some(name.to_string()),
            None => self
                .properties
                .push((property.to_string(), Property { display_name: Some(name.to_string()), extra: Vec::new() })),
        }
    }

    pub fn add_summary(&mut self, name: &str, expression: &str) -> Result<(), ModelError> {
        add_entry(&mut self.summaries, name, expression, "summaries")
    }

    pub fn remove_summary(&mut self, name: &str) {
        remove_entry(&mut self.summaries, name);
    }

    pub fn rename_summary(&mut self, old: &str, new: &str) -> Result<(), ModelError> {
        rename_entry(&mut self.summaries, old, new, "summaries")
    }

    fn name_taken(&self, name: &str, skip: Option<usize>) -> bool {
        self.views.iter().enumerate().any(|(index, view)| Some(index) != skip && view.name.as_deref() == Some(name))
    }

    fn view_at(&self, index: usize) -> Result<&View, ModelError> {
        self.views.get(index).ok_or_else(|| ModelError::new(format!("views[{index}]"), "there is no such view"))
    }

    fn view_at_mut(&mut self, index: usize) -> Result<&mut View, ModelError> {
        self.views.get_mut(index).ok_or_else(|| ModelError::new(format!("views[{index}]"), "there is no such view"))
    }

    fn to_node(&self) -> YamlOwned {
        let mut map = MappingOwned::new();
        if let Some(filters) = &self.filters {
            map.insert(yaml_text("filters"), filters.to_node());
        }
        if !self.formulas.is_empty() {
            map.insert(yaml_text("formulas"), text_map_node(&self.formulas));
        }
        if !self.properties.is_empty() {
            map.insert(yaml_text("properties"), properties_node(&self.properties));
        }
        if !self.summaries.is_empty() {
            map.insert(yaml_text("summaries"), text_map_node(&self.summaries));
        }
        if !self.views.is_empty() {
            map.insert(yaml_text("views"), yaml_seq(self.views.iter().map(View::to_node)));
        }
        put_extra(&mut map, &self.extra);
        YamlOwned::Mapping(map)
    }
}

impl View {
    /// A key this model does not know, for example `rowHeight`.
    pub fn option(&self, key: &str) -> Option<&YamlOwned> {
        self.extra.iter().find(|(name, _)| name == key).map(|(_, value)| value)
    }

    /// Writes a key this model does not know, in place if the file already has it.
    pub fn set_option(&mut self, key: &str, value: YamlOwned) {
        match self.extra.iter_mut().find(|(name, _)| name == key) {
            Some((_, old)) => *old = value,
            None => self.extra.push((key.to_string(), value)),
        }
    }

    fn to_node(&self) -> YamlOwned {
        let mut map = MappingOwned::new();
        if let Some(kind) = &self.kind {
            map.insert(yaml_text("type"), yaml_text(kind));
        }
        if let Some(name) = &self.name {
            map.insert(yaml_text("name"), yaml_text(name));
        }
        if let Some(limit) = self.limit {
            map.insert(yaml_text("limit"), YamlOwned::Value(ScalarOwned::Integer(i64::from(limit))));
        }
        if let Some(filters) = &self.filters {
            map.insert(yaml_text("filters"), filters.to_node());
        }
        if let Some(group) = &self.group_by {
            map.insert(yaml_text("groupBy"), group.to_node());
        }
        if let Some(order) = &self.group_order {
            map.insert(
                yaml_text("groupOrder"),
                yaml_seq(order.iter().map(|group| match group {
                    Some(text) => yaml_text(text),
                    None => YamlOwned::Value(ScalarOwned::Null),
                })),
            );
        }
        if !self.sort.is_empty() {
            map.insert(yaml_text("sort"), yaml_seq(self.sort.iter().map(Sort::to_node)));
        }
        if !self.order.is_empty() {
            map.insert(yaml_text("order"), text_list_node(&self.order));
        }
        if !self.summaries.is_empty() {
            map.insert(yaml_text("summaries"), text_map_node(&self.summaries));
        }
        put_extra(&mut map, &self.extra);
        YamlOwned::Mapping(map)
    }

    pub fn option_text(&self, key: &str) -> Option<&str> {
        self.option(key)?.as_str()
    }

    pub fn option_number(&self, key: &str) -> Option<f64> {
        option_number(self.option(key)?)
    }

    pub fn option_bool(&self, key: &str) -> Option<bool> {
        self.option(key)?.as_bool()
    }

    /// A text or a list of texts, empty ones left out.
    pub fn option_texts(&self, key: &str) -> Vec<String> {
        let Some(value) = self.option(key) else { return Vec::new() };
        let items = match value {
            YamlOwned::Sequence(items) => items.iter().collect(),
            value => vec![value],
        };
        items.into_iter().filter_map(|item| item.as_str()).filter(|text| !text.is_empty()).map(str::to_owned).collect()
    }

    /// Removes a key this model does not know.
    pub fn remove_option(&mut self, key: &str) {
        self.extra.retain(|(name, _)| name != key);
    }

    pub fn set_option_texts(&mut self, key: &str, values: &[String]) {
        self.set_option(key, text_list_node(values));
    }

    pub fn option_numbers(&self, key: &str) -> Option<Vec<(String, f64)>> {
        self.option(key)?
            .as_mapping()?
            .iter()
            .map(|(key, value)| Some((key.as_str()?.to_owned(), option_number(value)?)))
            .collect()
    }

    pub fn set_option_text(&mut self, key: &str, value: &str) {
        self.set_option(key, yaml_text(value));
    }

    pub fn set_option_number(&mut self, key: &str, value: f64) {
        self.set_option(key, yaml_number(value));
    }

    pub fn set_option_bool(&mut self, key: &str, value: bool) {
        self.set_option(key, YamlOwned::Value(ScalarOwned::Boolean(value)));
    }

    pub fn set_option_numbers(&mut self, key: &str, values: &[(String, f64)]) {
        let map = values.iter().map(|(key, value)| (yaml_text(key), yaml_number(*value))).collect();
        self.set_option(key, YamlOwned::Mapping(map));
    }
}

fn option_number(value: &YamlOwned) -> Option<f64> {
    value.as_floating_point().or_else(|| value.as_integer().map(|value| value as f64))
}

fn yaml_number(value: f64) -> YamlOwned {
    YamlOwned::Value(ScalarOwned::FloatingPoint(value.into()))
}

impl Sort {
    fn to_node(&self) -> YamlOwned {
        let mut map = MappingOwned::new();
        map.insert(yaml_text("property"), yaml_text(&self.property));
        map.insert(yaml_text("direction"), yaml_text(self.direction.text()));
        YamlOwned::Mapping(map)
    }
}

impl Filter {
    fn to_node(&self) -> YamlOwned {
        match self {
            Self::Expr(text) => yaml_text(text),
            Self::And(filters) => filter_node("and", filters),
            Self::Or(filters) => filter_node("or", filters),
            Self::Not(filters) => filter_node("not", filters),
        }
    }
}

fn filter_node(key: &str, filters: &[Filter]) -> YamlOwned {
    let mut map = MappingOwned::new();
    map.insert(yaml_text(key), yaml_seq(filters.iter().map(Filter::to_node)));
    YamlOwned::Mapping(map)
}

fn as_text(value: &YamlOwned, place: &str) -> Result<String, ModelError> {
    match value {
        YamlOwned::Value(ScalarOwned::String(text)) => Ok(text.clone()),
        _ => Err(ModelError::new(place, "expected text")),
    }
}

fn as_sequence<'a>(value: &'a YamlOwned, place: &str) -> Result<&'a [YamlOwned], ModelError> {
    match value {
        YamlOwned::Sequence(items) => Ok(items),
        _ => Err(ModelError::new(place, "expected a list")),
    }
}

fn as_mapping<'a>(value: &'a YamlOwned, place: &str) -> Result<&'a MappingOwned, ModelError> {
    match value {
        YamlOwned::Mapping(fields) => Ok(fields),
        _ => Err(ModelError::new(place, "expected a mapping")),
    }
}

/// `None` for a value that says nothing: the key is there, its value is null.
fn optional<T>(
    value: &YamlOwned,
    read: impl FnOnce(&YamlOwned, &str) -> Result<T, ModelError>,
    place: &str,
) -> Result<Option<T>, ModelError> {
    match value {
        YamlOwned::Value(ScalarOwned::Null) | YamlOwned::BadValue => Ok(None),
        value => Ok(Some(read(value, place)?)),
    }
}

fn filter(value: &YamlOwned, place: &str) -> Result<Filter, ModelError> {
    match value {
        YamlOwned::Value(ScalarOwned::String(text)) => Ok(Filter::Expr(text.clone())),
        YamlOwned::Mapping(fields) => {
            let mut entries = fields.iter();
            let Some((key, value)) = entries.next() else {
                return Err(ModelError::new(place, "a filter has exactly one of and, or or not"));
            };
            if entries.next().is_some() {
                return Err(ModelError::new(place, "a filter has exactly one of and, or or not"));
            }
            let name = as_text(key, place)?;
            let items_place = format!("{place}.{name}");
            let list = as_sequence(value, &items_place)?
                .iter()
                .enumerate()
                .map(|(index, item)| filter(item, &format!("{items_place}[{index}]")))
                .collect::<Result<Vec<Filter>, ModelError>>()?;
            match name.as_str() {
                "and" => Ok(Filter::And(list)),
                "or" => Ok(Filter::Or(list)),
                "not" => Ok(Filter::Not(list)),
                other => Err(ModelError::new(items_place, format!("a filter is and, or or not, not {other:?}"))),
            }
        }
        _ => Err(ModelError::new(place, "a filter is text or a mapping")),
    }
}

fn text_list(value: &YamlOwned, place: &str) -> Result<Vec<String>, ModelError> {
    as_sequence(value, place)?
        .iter()
        .enumerate()
        .map(|(index, item)| as_text(item, &format!("{place}[{index}]")))
        .collect()
}

fn text_map(value: &YamlOwned, place: &str) -> Result<Vec<(String, String)>, ModelError> {
    let fields = as_mapping(value, place)?;
    fields
        .iter()
        .map(|(key, value)| {
            let name = as_text(key, place)?;
            let entry_place = format!("{place}.{name}");
            Ok((name, as_text(value, &entry_place)?))
        })
        .collect()
}

fn properties(value: &YamlOwned, place: &str) -> Result<Vec<(String, Property)>, ModelError> {
    let fields = as_mapping(value, place)?;
    let mut out = Vec::with_capacity(fields.len());
    for (key, value) in fields {
        let name = as_text(key, place)?;
        let entry_place = format!("{place}.{name}");
        let mut settings = Property::default();
        let value = match value {
            YamlOwned::Value(ScalarOwned::Null) | YamlOwned::BadValue => None,
            value => Some(as_mapping(value, &entry_place)?),
        };
        let Some(value) = value else {
            out.push((name, settings));
            continue;
        };
        for (key, value) in value {
            let field = as_text(key, &entry_place)?;
            let field_place = format!("{entry_place}.{field}");
            match field.as_str() {
                "displayName" => settings.display_name = optional(value, as_text, &field_place)?,
                _ => settings.extra.push((field.clone(), value.clone())),
            }
        }
        out.push((name, settings));
    }
    Ok(out)
}

fn views(value: &YamlOwned, place: &str) -> Result<Vec<View>, ModelError> {
    as_sequence(value, place)?
        .iter()
        .enumerate()
        .map(|(index, item)| view(item, &format!("{place}[{index}]")))
        .collect()
}

fn view(value: &YamlOwned, place: &str) -> Result<View, ModelError> {
    let fields = as_mapping(value, place)?;
    let mut view = View::default();
    for (key, value) in fields {
        let field = as_text(key, place)?;
        let field_place = format!("{place}.{field}");
        match field.as_str() {
            "type" => view.kind = optional(value, as_text, &field_place)?,
            "name" => view.name = optional(value, as_text, &field_place)?,
            "limit" => view.limit = optional(value, limit, &field_place)?,
            "filters" => view.filters = optional(value, filter, &field_place)?,
            "groupBy" => view.group_by = optional(value, ordered, &field_place)?,
            "groupOrder" => view.group_order = optional(value, group_order, &field_place)?,
            "sort" => view.sort = optional(value, sorts, &field_place)?.unwrap_or_default(),
            "order" => view.order = optional(value, text_list, &field_place)?.unwrap_or_default(),
            "summaries" => view.summaries = optional(value, text_map, &field_place)?.unwrap_or_default(),
            _ => view.extra.push((field.clone(), value.clone())),
        }
    }
    Ok(view)
}

fn limit(value: &YamlOwned, place: &str) -> Result<u32, ModelError> {
    match value {
        YamlOwned::Value(ScalarOwned::Integer(number)) => {
            u32::try_from(*number).map_err(|_| ModelError::new(place, "a limit is a whole number from 0 up"))
        }
        _ => Err(ModelError::new(place, "a limit is a whole number from 0 up")),
    }
}

fn sorts(value: &YamlOwned, place: &str) -> Result<Vec<Sort>, ModelError> {
    as_sequence(value, place)?
        .iter()
        .enumerate()
        .map(|(index, item)| ordered(item, &format!("{place}[{index}]")))
        .collect()
}

fn ordered(value: &YamlOwned, place: &str) -> Result<Sort, ModelError> {
    let fields = as_mapping(value, place)?;
    let mut property = None;
    let mut direction = None;
    for (key, value) in fields {
        let field = as_text(key, place)?;
        let field_place = format!("{place}.{field}");
        match field.as_str() {
            "property" => property = Some(as_text(value, &field_place)?),
            "direction" => direction = Some(Direction::read(value, &field_place)?),
            _ => {}
        }
    }
    let property = property.ok_or_else(|| ModelError::new(format!("{place}.property"), "a property is missing"))?;
    let direction = direction.ok_or_else(|| ModelError::new(format!("{place}.direction"), "a direction is missing"))?;
    Ok(Sort { property, direction })
}

fn group_order(value: &YamlOwned, place: &str) -> Result<Vec<Option<String>>, ModelError> {
    as_sequence(value, place)?
        .iter()
        .enumerate()
        .map(|(index, item)| optional(item, as_text, &format!("{place}[{index}]")))
        .collect()
}

fn yaml_text(text: &str) -> YamlOwned {
    YamlOwned::Value(ScalarOwned::String(text.to_string()))
}

fn yaml_seq(items: impl IntoIterator<Item = YamlOwned>) -> YamlOwned {
    YamlOwned::Sequence(items.into_iter().collect())
}

fn text_list_node(items: &[String]) -> YamlOwned {
    yaml_seq(items.iter().map(|item| yaml_text(item)))
}

fn text_map_node(entries: &[(String, String)]) -> YamlOwned {
    let mut map = MappingOwned::new();
    for (key, value) in entries {
        map.insert(yaml_text(key), yaml_text(value));
    }
    YamlOwned::Mapping(map)
}

fn properties_node(entries: &[(String, Property)]) -> YamlOwned {
    let mut map = MappingOwned::new();
    for (key, settings) in entries {
        let mut fields = MappingOwned::new();
        if let Some(name) = &settings.display_name {
            fields.insert(yaml_text("displayName"), yaml_text(name));
        }
        put_extra(&mut fields, &settings.extra);
        map.insert(yaml_text(key), YamlOwned::Mapping(fields));
    }
    YamlOwned::Mapping(map)
}

fn put_extra(map: &mut MappingOwned, extra: &[(String, YamlOwned)]) {
    for (key, value) in extra {
        map.insert(yaml_text(key), value.clone());
    }
}

fn add_entry(entries: &mut Vec<(String, String)>, name: &str, expression: &str, place: &str) -> Result<(), ModelError> {
    if entries.iter().any(|(key, _)| key == name) {
        return Err(ModelError::new(format!("{place}.{name}"), "there is already an entry with this name"));
    }
    entries.push((name.to_string(), expression.to_string()));
    Ok(())
}

fn remove_entry(entries: &mut Vec<(String, String)>, name: &str) {
    entries.retain(|(key, _)| key != name);
}

fn rename_entry(entries: &mut [(String, String)], old: &str, new: &str, place: &str) -> Result<(), ModelError> {
    if entries.iter().any(|(key, _)| key == new) {
        return Err(ModelError::new(format!("{place}.{new}"), "there is already an entry with this name"));
    }
    let Some(entry) = entries.iter_mut().find(|(key, _)| key == old) else {
        return Err(ModelError::new(format!("{place}.{old}"), "there is no entry with this name"));
    };
    entry.0 = new.to_string();
    Ok(())
}

fn rename_reference(property: &mut String, was: &str, now: &str) {
    if property == was {
        *property = now.to_string();
    }
}

fn duplicate_name(name: &str) -> ModelError {
    ModelError::new("views", format!("there is already a view named {name:?}"))
}

#[cfg(test)]
mod tests;
