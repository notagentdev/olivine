/// The knowledge graph of a vault, ready to lay out and draw.
///
/// Produced by `olivin-index`, consumed by `olivin-graph-view`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphData {
    pub nodes: Vec<GraphNode>,
    /// Undirected for layout purposes; at most one edge per node pair, no
    /// self-loops.
    pub edges: Vec<GraphEdge>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphNode {
    /// Stable identity across rebuilds of the graph, so positions carry over.
    /// For files it is the vault path (`notes/a.md`), for unresolved links
    /// `?` + the lower-cased target (`?missing note`), for tags `#` + the tag.
    pub id: String,
    /// What to draw next to the node.
    pub label: String,
    pub kind: NodeKind,
    /// Number of edges at this node.
    pub degree: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeKind {
    Note,
    Canvas,
    /// A linked file that is neither note nor canvas.
    Attachment,
    /// A link target that does not exist in the vault.
    Unresolved,
    Tag,
}

/// Indices into [`GraphData::nodes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GraphEdge {
    pub source: u32,
    pub target: u32,
}
