//! What is under a point of the board.

use olivin_canvas::{Node, NodeType};
use olivin_core::{Rect, Vec2};

/// The side of the resize handle, in view pixels.
pub const HANDLE_SIZE: f32 = 10.0;

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// The resize handle of the selected node.
    Resize(usize),
    /// A node of the document, by its index in `CanvasDoc::nodes`.
    Node(usize),
    /// Nothing: the empty background.
    Background,
}

/// The square resize handle drawn at the bottom-right corner of `rect`.
pub fn handle(rect: Rect, size: f32) -> Rect {
    Rect::from_center_size(rect.max, Vec2::new(size, size))
}

/// What is under `point`, in world units; `handle_size` is the resize handle's
/// size in world units.
///
/// The handle of the selection wins over everything, then the topmost node,
/// and a card wins over a group it lies in: a group is a frame around other
/// nodes, not something that covers them.
pub fn hit(nodes: &[Node], selected: Option<usize>, point: Vec2, handle_size: f32) -> Hit {
    if let Some(index) = selected
        && let Some(node) = nodes.get(index)
        && handle(node.rect(), handle_size).contains(point)
    {
        return Hit::Resize(index);
    }
    for is_group in [false, true] {
        let under = nodes
            .iter()
            .enumerate()
            .rev()
            .find(|(_, node)| (node.kind == NodeType::Group) == is_group && node.rect().contains(point));
        if let Some((index, _)) = under {
            return Hit::Node(index);
        }
    }
    Hit::Background
}

/// The nodes lying entirely inside the group at `group`, the group excluded.
pub fn contained(nodes: &[Node], group: usize) -> Vec<usize> {
    let Some(outer) = nodes.get(group).map(Node::rect) else {
        return Vec::new();
    };
    nodes
        .iter()
        .enumerate()
        .filter(|(index, node)| *index != group && encloses(outer, node.rect()))
        .map(|(index, _)| index)
        .collect()
}

fn encloses(outer: Rect, inner: Rect) -> bool {
    outer.min.x <= inner.min.x && outer.min.y <= inner.min.y && outer.max.x >= inner.max.x && outer.max.y >= inner.max.y
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, kind: NodeType, x: i64, y: i64, width: i64, height: i64) -> Node {
        Node {
            id: id.to_owned(),
            x,
            y,
            width,
            height,
            color: None,
            kind,
            text: None,
            file: None,
            subpath: None,
            url: None,
            label: None,
            background: None,
            background_style: None,
            extra: Default::default(),
        }
    }

    /// A group at the origin with a card inside it, drawn above the group.
    fn board() -> Vec<Node> {
        vec![
            node("group", NodeType::Group, 0, 0, 600, 400),
            node("under", NodeType::Text, 20, 20, 200, 100),
            node("over", NodeType::Text, 40, 40, 200, 100),
        ]
    }

    #[test]
    fn the_topmost_node_wins() {
        let nodes = board();
        assert_eq!(hit(&nodes, None, Vec2::new(50.0, 50.0), 10.0), Hit::Node(2));
        // Only the lower card here.
        assert_eq!(hit(&nodes, None, Vec2::new(25.0, 25.0), 10.0), Hit::Node(1));
    }

    #[test]
    fn a_card_wins_over_the_group_it_lies_in() {
        let mut nodes = board();
        // A group drawn above the card still does not cover it.
        let group = node("front", NodeType::Group, -20, -20, 600, 400);
        nodes.push(group);
        assert_eq!(hit(&nodes, None, Vec2::new(50.0, 50.0), 10.0), Hit::Node(2));
        // Empty space of the group is the group.
        assert_eq!(hit(&nodes, None, Vec2::new(500.0, 300.0), 10.0), Hit::Node(3));
    }

    #[test]
    fn the_resize_handle_wins_over_the_card() {
        let nodes = board();
        let corner = Vec2::new(240.0, 140.0);
        assert_eq!(hit(&nodes, None, corner, 10.0), Hit::Node(2));
        assert_eq!(hit(&nodes, Some(2), corner, 10.0), Hit::Resize(2));
        // Away from the corner the handle is not in the way.
        assert_eq!(hit(&nodes, Some(2), Vec2::new(100.0, 100.0), 10.0), Hit::Node(2));
    }

    #[test]
    fn the_background_is_neither() {
        let nodes = board();
        assert_eq!(hit(&nodes, None, Vec2::new(-50.0, 60.0), 10.0), Hit::Background);
        assert_eq!(hit(&[], None, Vec2::ZERO, 10.0), Hit::Background);
    }

    #[test]
    fn a_group_takes_the_nodes_that_lie_inside_it() {
        let mut nodes = board();
        // Overlaps the group but sticks out of it.
        nodes.push(node("half", NodeType::Text, 500, 300, 400, 100));
        assert_eq!(contained(&nodes, 0), vec![1, 2]);
        assert!(contained(&nodes, 1).is_empty());
    }

    #[test]
    fn the_handle_sits_on_the_bottom_right_corner() {
        let rect = Rect::from_origin_size(Vec2::new(10.0, 20.0), Vec2::new(100.0, 50.0));
        let handle = handle(rect, 10.0);
        assert_eq!(handle.center(), Vec2::new(110.0, 70.0));
        assert_eq!(handle.size(), Vec2::new(10.0, 10.0));
    }
}
