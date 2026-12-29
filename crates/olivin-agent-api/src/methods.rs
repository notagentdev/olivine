use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    Control,
    Admin,
}

impl Access {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Control => "control",
            Self::Admin => "admin",
        }
    }

    pub(crate) fn from_class_tag(tag: &str) -> Option<Self> {
        match tag {
            "@read" => Some(Self::Read),
            "@write" => Some(Self::Write),
            "@control" => Some(Self::Control),
            "@admin" => Some(Self::Admin),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamKind {
    Text,
    Integer,
    Flag,
    List,
    Json,
}

impl ParamKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Integer => "integer",
            Self::Flag => "flag",
            Self::List => "list",
            Self::Json => "json",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    Path,
    Command,
    Url,
    Key,
}

impl Resource {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Path => "path",
            Self::Command => "command",
            Self::Url => "url",
            Self::Key => "key",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Param {
    pub name: &'static str,
    pub kind: ParamKind,
    pub required: bool,
    pub resource: Option<Resource>,
    pub summary: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Method {
    pub name: &'static str,
    pub access: Access,
    pub summary: &'static str,
    pub params: &'static [Param],
}

pub const EVENT_KINDS: &[&str] = &[
    "file.created",
    "file.changed",
    "file.deleted",
    "file.renamed",
    "tab.active",
    "task.created",
    "task.updated",
    "task.deleted",
    "task.completed",
    "task.archived",
    "task.unarchived",
    "task.instance_completed",
    "task.instance_skipped",
    "time.started",
    "time.stopped",
    "pomodoro.started",
    "pomodoro.completed",
    "pomodoro.interrupted",
];

const fn param(
    name: &'static str,
    kind: ParamKind,
    required: bool,
    resource: Option<Resource>,
    summary: &'static str,
) -> Param {
    Param { name, kind, required, resource, summary }
}

const TASK: Param = param("path", ParamKind::Text, true, Some(Resource::Path), "Path of the task note");
const ANY_TASK: Param = param("path", ParamKind::Text, false, Some(Resource::Path), "Path of a task note");
const DAY: Param = param("date", ParamKind::Text, false, None, "Day as YYYY-MM-DD");
const TEXT: Param = param("text", ParamKind::Text, true, None, "A task in words");

const fn task(name: &'static str, access: Access, summary: &'static str, params: &'static [Param]) -> Method {
    Method { name, access, summary, params }
}

const PAGE: Param = param("url", ParamKind::Text, true, Some(Resource::Url), "Address of the page");
const ELEMENT: Param = param("ref", ParamKind::Text, true, None, "Element ref from web.snapshot");

const METHODS: &[Method] = &[
    Method { name: "app.info", access: Access::Read, summary: "Read app and vault information", params: &[] },
    Method { name: "app.methods", access: Access::Read, summary: "List available API methods", params: &[] },
    Method { name: "app.access", access: Access::Read, summary: "Read the active profile permissions", params: &[] },
    Method { name: "commands.list", access: Access::Read, summary: "List available palette commands", params: &[] },
    Method {
        name: "commands.run",
        access: Access::Control,
        summary: "Run a palette command",
        params: &[param("id", ParamKind::Text, true, Some(Resource::Command), "Command identifier")],
    },
    Method {
        name: "files.list",
        access: Access::Read,
        summary: "List files in the vault or a folder",
        params: &[
            param("folder", ParamKind::Text, false, Some(Resource::Path), "Folder path to list"),
            param("ext", ParamKind::Text, false, None, "Filter by file extension"),
            param("recursive", ParamKind::Flag, false, None, "Include nested folders"),
        ],
    },
    Method {
        name: "files.read",
        access: Access::Read,
        summary: "Read the text of a file",
        params: &[param("path", ParamKind::Text, true, Some(Resource::Path), "File path")],
    },
    Method {
        name: "files.create",
        access: Access::Write,
        summary: "Create a new file",
        params: &[
            param("path", ParamKind::Text, true, Some(Resource::Path), "File path"),
            param("text", ParamKind::Text, false, None, "Initial file text"),
            param("open", ParamKind::Flag, false, None, "Open the created file"),
        ],
    },
    Method {
        name: "files.write",
        access: Access::Write,
        summary: "Replace the text of a file",
        params: &[
            param("path", ParamKind::Text, true, Some(Resource::Path), "File path"),
            param("text", ParamKind::Text, true, None, "New file text"),
            param("force", ParamKind::Flag, false, None, "Overwrite even with unsaved changes"),
        ],
    },
    Method {
        name: "files.append",
        access: Access::Write,
        summary: "Append text to a file",
        params: &[
            param("path", ParamKind::Text, true, Some(Resource::Path), "File path"),
            param("text", ParamKind::Text, true, None, "Text to append"),
        ],
    },
    Method {
        name: "files.prepend",
        access: Access::Write,
        summary: "Prepend text to a file",
        params: &[
            param("path", ParamKind::Text, true, Some(Resource::Path), "File path"),
            param("text", ParamKind::Text, true, None, "Text to prepend"),
        ],
    },
    Method {
        name: "files.patch",
        access: Access::Write,
        summary: "Replace text inside a file",
        params: &[
            param("path", ParamKind::Text, true, Some(Resource::Path), "File path"),
            param("old", ParamKind::Text, true, None, "Text to replace"),
            param("new", ParamKind::Text, true, None, "Replacement text"),
            param("all", ParamKind::Flag, false, None, "Replace every occurrence"),
        ],
    },
    Method {
        name: "files.move",
        access: Access::Write,
        summary: "Move or rename a file or folder",
        params: &[
            param("from", ParamKind::Text, true, Some(Resource::Path), "Current path"),
            param("to", ParamKind::Text, true, Some(Resource::Path), "New path"),
        ],
    },
    Method {
        name: "files.delete",
        access: Access::Write,
        summary: "Delete a file or folder",
        params: &[param("path", ParamKind::Text, true, Some(Resource::Path), "Path to delete")],
    },
    Method {
        name: "folders.create",
        access: Access::Write,
        summary: "Create a folder",
        params: &[param("path", ParamKind::Text, true, Some(Resource::Path), "Folder path")],
    },
    Method {
        name: "search.query",
        access: Access::Read,
        summary: "Search notes by content and operators",
        params: &[
            param("query", ParamKind::Text, true, None, "Search query"),
            param("limit", ParamKind::Integer, false, None, "Maximum number of results"),
        ],
    },
    Method {
        name: "search.files",
        access: Access::Read,
        summary: "Find files by name",
        params: &[
            param("query", ParamKind::Text, true, None, "Name query"),
            param("limit", ParamKind::Integer, false, None, "Maximum number of results"),
        ],
    },
    Method {
        name: "links.outgoing",
        access: Access::Read,
        summary: "List outgoing links from a note",
        params: &[param("path", ParamKind::Text, true, Some(Resource::Path), "Note path")],
    },
    Method {
        name: "links.backlinks",
        access: Access::Read,
        summary: "List backlinks to a file",
        params: &[param("path", ParamKind::Text, true, Some(Resource::Path), "Target path")],
    },
    Method { name: "links.unresolved", access: Access::Read, summary: "List unresolved links", params: &[] },
    Method { name: "tags.list", access: Access::Read, summary: "List all tags in the vault", params: &[] },
    Method {
        name: "tags.files",
        access: Access::Read,
        summary: "List notes carrying a tag",
        params: &[param("tag", ParamKind::Text, true, None, "Tag name")],
    },
    Method {
        name: "properties.read",
        access: Access::Read,
        summary: "Read front matter properties of a note",
        params: &[param("path", ParamKind::Text, true, Some(Resource::Path), "Note path")],
    },
    Method {
        name: "properties.set",
        access: Access::Write,
        summary: "Set a front matter property on a note",
        params: &[
            param("path", ParamKind::Text, true, Some(Resource::Path), "Note path"),
            param("name", ParamKind::Text, true, None, "Property name"),
            param("value", ParamKind::Json, true, None, "Property value"),
        ],
    },
    Method {
        name: "properties.remove",
        access: Access::Write,
        summary: "Remove a front matter property from a note",
        params: &[
            param("path", ParamKind::Text, true, Some(Resource::Path), "Note path"),
            param("name", ParamKind::Text, true, None, "Property name"),
        ],
    },
    Method {
        name: "outline.read",
        access: Access::Read,
        summary: "Read the heading outline of a note",
        params: &[param("path", ParamKind::Text, true, Some(Resource::Path), "Note path")],
    },
    Method { name: "graph.read", access: Access::Read, summary: "Read the vault link graph", params: &[] },
    Method {
        name: "bases.views",
        access: Access::Read,
        summary: "List views of a base file",
        params: &[param("path", ParamKind::Text, true, Some(Resource::Path), "Base file path")],
    },
    Method {
        name: "bases.query",
        access: Access::Read,
        summary: "Query rows of a base file",
        params: &[
            param("path", ParamKind::Text, true, Some(Resource::Path), "Base file path"),
            param("view", ParamKind::Text, false, None, "View name"),
        ],
    },
    Method { name: "workspace.tabs", access: Access::Read, summary: "List open workspace tabs", params: &[] },
    Method { name: "workspace.active", access: Access::Read, summary: "Read the active tab", params: &[] },
    Method {
        name: "workspace.open",
        access: Access::Control,
        summary: "Open a file in the workspace",
        params: &[
            param("path", ParamKind::Text, true, Some(Resource::Path), "File path"),
            param("new_tab", ParamKind::Flag, false, None, "Open in a new tab"),
        ],
    },
    Method {
        name: "editor.insert",
        access: Access::Control,
        summary: "Insert text at the active editor caret",
        params: &[param("text", ParamKind::Text, true, None, "Text to insert")],
    },
    Method {
        name: "web.open",
        access: Access::Control,
        summary: "Open a URL in the web view",
        params: &[param("url", ParamKind::Text, true, Some(Resource::Url), "URL to open")],
    },
    Method {
        name: "web.downloads",
        access: Access::Control,
        summary: "List download statuses for an open page",
        params: &[PAGE],
    },
    Method {
        name: "web.cancelDownload",
        access: Access::Control,
        summary: "Cancel a download belonging to an open page",
        params: &[PAGE, param("id", ParamKind::Text, true, None, "Opaque download identifier")],
    },
    Method {
        name: "web.eval",
        access: Access::Control,
        summary: "Run JavaScript on the specified page and return a synchronous JSON value",
        params: &[PAGE, param("script", ParamKind::Text, true, None, "JavaScript source")],
    },
    Method {
        name: "web.screenshot",
        access: Access::Control,
        summary: "Render the visible page DOM to a bounded PNG, excluding private fields and frames",
        params: &[PAGE],
    },
    Method {
        name: "web.cookies",
        access: Access::Control,
        summary: "List script-visible cookie names on the specified page without their values",
        params: &[PAGE],
    },
    Method {
        name: "web.deleteCookie",
        access: Access::Control,
        summary: "Expire a named host-only cookie at the site root",
        params: &[PAGE, param("name", ParamKind::Text, true, None, "Cookie name")],
    },
    Method {
        name: "web.snapshot",
        access: Access::Control,
        summary: "Read a web page as an outline with element refs",
        params: &[
            PAGE,
            param("full", ParamKind::Flag, false, None, "Also headings, list items, cells and regions"),
            param("from", ParamKind::Integer, false, None, "Element to start with: the `next` of the answer before"),
        ],
    },
    Method {
        name: "web.click",
        access: Access::Control,
        summary: "Click an element of a web page",
        params: &[PAGE, ELEMENT, param("double", ParamKind::Flag, false, None, "Double click")],
    },
    Method {
        name: "web.fill",
        access: Access::Control,
        summary: "Set the text of a field of a web page",
        params: &[PAGE, ELEMENT, param("text", ParamKind::Text, true, None, "Text of the field")],
    },
    Method {
        name: "web.upload",
        access: Access::Control,
        summary: "Upload a vault file to a page",
        params: &[PAGE, ELEMENT, param("path", ParamKind::Text, true, Some(Resource::Path), "Vault file path")],
    },
    Method {
        name: "web.press",
        access: Access::Control,
        summary: "Press a key on an element of a web page",
        params: &[PAGE, ELEMENT, param("key", ParamKind::Text, true, None, "Key such as Enter, Escape, Tab or a")],
    },
    Method {
        name: "web.select",
        access: Access::Control,
        summary: "Choose options of a list of a web page",
        params: &[PAGE, ELEMENT, param("values", ParamKind::List, true, None, "Values or texts of the options")],
    },
    Method {
        name: "web.scroll",
        access: Access::Control,
        summary: "Scroll a web page or one of its elements",
        params: &[
            PAGE,
            param("ref", ParamKind::Text, false, None, "Element ref from web.snapshot"),
            param("dx", ParamKind::Integer, false, None, "Points to the right"),
            param("dy", ParamKind::Integer, false, None, "Points down"),
        ],
    },
    Method {
        name: "web.wait",
        access: Access::Control,
        summary: "Wait until an element of a web page is visible or the page has loaded",
        params: &[
            PAGE,
            param("selector", ParamKind::Text, false, None, "CSS selector"),
            param("timeout", ParamKind::Integer, false, None, "Milliseconds, 5000 by default, at most 25000"),
        ],
    },
    Method {
        name: "web.get",
        access: Access::Control,
        summary: "Read the text, value, an attribute or a state of an element of a web page",
        params: &[
            PAGE,
            ELEMENT,
            param("what", ParamKind::Text, true, None, "text, value, attribute, visible, enabled or checked"),
            param("attribute", ParamKind::Text, false, None, "Name of the attribute"),
        ],
    },
    Method {
        name: "widgets.errors",
        access: Access::Read,
        summary: "Read what a widget hit since its last change",
        params: &[param("path", ParamKind::Text, true, Some(Resource::Path), "Widget path")],
    },
    Method {
        name: "widgets.run",
        access: Access::Control,
        summary: "Run JavaScript in an open widget and read what it returns",
        params: &[
            param("path", ParamKind::Text, true, Some(Resource::Path), "Widget path"),
            param("code", ParamKind::Text, true, None, "Body of an async function"),
        ],
    },
    Method { name: "settings.get", access: Access::Read, summary: "Read app settings", params: &[] },
    Method {
        name: "settings.set",
        access: Access::Admin,
        summary: "Change an app setting",
        params: &[
            param("key", ParamKind::Text, true, Some(Resource::Key), "Setting key"),
            param("value", ParamKind::Json, true, None, "Setting value"),
        ],
    },
    task(
        "tasks.list",
        Access::Read,
        "List task notes",
        &[
            param("limit", ParamKind::Integer, false, None, "Most tasks to return"),
            param("offset", ParamKind::Integer, false, None, "Tasks to leave out first"),
        ],
    ),
    task(
        "tasks.query",
        Access::Read,
        "Query tasks in the Tasks language or with a TaskNotes filter",
        &[
            param("source", ParamKind::Text, false, None, "Query of the Tasks language"),
            param("filter", ParamKind::Json, false, None, "TaskNotes filter group"),
        ],
    ),
    task("tasks.get", Access::Read, "Read one task note with its body", &[TASK]),
    task(
        "tasks.create",
        Access::Write,
        "Create a task note",
        &[param("task", ParamKind::Json, true, None, "Fields as TaskNotes names them, title required")],
    ),
    task(
        "tasks.capture",
        Access::Write,
        "Create a task note from words",
        &[
            TEXT,
            param("literal", ParamKind::Flag, false, None, "Take the text as the title"),
            param("task", ParamKind::Json, false, None, "Fields that win over the words"),
        ],
    ),
    task("tasks.parse", Access::Read, "Parse words to a task without writing", &[TEXT]),
    task(
        "tasks.update",
        Access::Write,
        "Change fields of a task note",
        &[TASK, param("task", ParamKind::Json, true, None, "Fields to change; null clears")],
    ),
    task("tasks.delete", Access::Write, "Delete a task note", &[TASK]),
    task("tasks.toggle", Access::Write, "Move a task to its next status", &[TASK]),
    task("tasks.archive", Access::Write, "Archive or restore a task note", &[TASK]),
    task("tasks.complete", Access::Write, "Complete one instance of a recurring task", &[TASK, DAY]),
    task("tasks.materialize", Access::Write, "Create the note of one occurrence", &[TASK, DAY]),
    task("tasks.relations", Access::Read, "Projects, subtasks and dependencies of a task", &[TASK]),
    task(
        "tasks.start",
        Access::Write,
        "Start time tracking",
        &[TASK, param("description", ParamKind::Text, false, None, "What the time is for")],
    ),
    task("tasks.stop", Access::Write, "Stop time tracking", &[ANY_TASK]),
    task("tasks.status", Access::Read, "Running time tracking, or the time of one task", &[ANY_TASK]),
    task(
        "tasks.summary",
        Access::Read,
        "Tracked time of a period",
        &[
            param("period", ParamKind::Text, false, None, "today, week, month or all"),
            param("from", ParamKind::Text, false, None, "First day"),
            param("to", ParamKind::Text, false, None, "Last day"),
        ],
    ),
    task(
        "tasks.pomodoro_start",
        Access::Write,
        "Start or go on with a Pomodoro",
        &[ANY_TASK, param("duration", ParamKind::Integer, false, None, "Minutes")],
    ),
    task("tasks.pomodoro_pause", Access::Write, "Pause the Pomodoro", &[]),
    task("tasks.pomodoro_resume", Access::Write, "Resume a paused Pomodoro", &[]),
    task("tasks.pomodoro_stop", Access::Write, "Stop the Pomodoro", &[]),
    task(
        "tasks.pomodoro_break",
        Access::Write,
        "Start a break",
        &[param("long", ParamKind::Flag, false, None, "The long break")],
    ),
    task("tasks.pomodoro_status", Access::Read, "State of the Pomodoro", &[]),
    task(
        "tasks.pomodoro_sessions",
        Access::Read,
        "Past Pomodoro sessions",
        &[param("limit", ParamKind::Integer, false, None, "Most sessions"), DAY],
    ),
    task("tasks.pomodoro_stats", Access::Read, "Pomodoro statistics of a day", &[DAY]),
    task("tasks.calendars", Access::Read, "Connected calendars and subscriptions", &[]),
    task(
        "tasks.events",
        Access::Read,
        "Events of the calendars",
        &[
            param("start", ParamKind::Text, false, None, "First day or time"),
            param("end", ParamKind::Text, false, None, "Last day or time"),
        ],
    ),
    task("tasks.model", Access::Read, "Statuses, priorities and fields of task notes", &[]),
    task("tasks.stats", Access::Read, "Counts of tasks", &[]),
    task("tasks.filters", Access::Read, "Values a filter can ask for", &[]),
    task("tasks.bases", Access::Write, "Write the default Base files of task notes", &[]),
    Method {
        name: "events.subscribe",
        access: Access::Read,
        summary: "Subscribe to server event notifications",
        params: &[param("kinds", ParamKind::List, false, None, "Event kinds to subscribe to")],
    },
];

pub fn methods() -> &'static [Method] {
    METHODS
}

pub fn method(name: &str) -> Option<&'static Method> {
    METHODS.iter().find(|entry| entry.name == name)
}

pub(crate) fn has_group(group: &str) -> bool {
    !group.is_empty() && METHODS.iter().any(|entry| entry.name.split_once('.').is_some_and(|(g, _)| g == group))
}

pub(crate) fn methods_json() -> Value {
    Value::Array(
        METHODS
            .iter()
            .map(|entry| {
                let params: Vec<Value> = entry
                    .params
                    .iter()
                    .map(|p| {
                        json!({
                            "name": p.name,
                            "kind": p.kind.as_str(),
                            "required": p.required,
                            "resource": p.resource.map(Resource::as_str),
                            "summary": p.summary,
                        })
                    })
                    .collect();
                json!({
                    "name": entry.name,
                    "access": entry.access.as_str(),
                    "summary": entry.summary,
                    "params": params,
                })
            })
            .collect(),
    )
}
