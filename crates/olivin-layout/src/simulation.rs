use olivin_core::Vec2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutParams {
    /// How strongly nodes push each other apart.
    pub repulsion: f32,
    /// Rest length of an edge in world units.
    pub link_distance: f32,
    /// Stiffness of an edge, 0 to 1.
    pub link_strength: f32,
    /// Pull towards the origin, keeps disconnected parts in view.
    pub center_strength: f32,
    /// Fraction of velocity lost per step, 0 to 1.
    pub velocity_decay: f32,
    /// Fraction of `alpha` lost per step.
    pub alpha_decay: f32,
    /// Below this `alpha` the simulation is settled.
    pub alpha_min: f32,
    /// Barnes-Hut accuracy: larger is faster and coarser.
    pub theta: f32,
}

impl Default for LayoutParams {
    fn default() -> Self {
        Self {
            repulsion: 120.0,
            link_distance: 40.0,
            link_strength: 0.7,
            center_strength: 0.03,
            velocity_decay: 0.4,
            alpha_decay: 0.0228,
            alpha_min: 0.001,
            theta: 0.9,
        }
    }
}

/// The quadtree is never deeper than this, so coincident nodes cannot
/// subdivide for ever and the traversal stack has a fixed size.
const MAX_DEPTH: u32 = 24;

/// Room for every cell the traversal can hold at once: at most three siblings
/// stay pending per level while four children are pushed.
const STACK_LEN: usize = (4 * MAX_DEPTH + 4) as usize;

/// Nodes closer than this have no direction to separate along; see
/// [`pair_push`].
const MIN_DISTANCE_SQUARED: f32 = 1e-6;

/// One quad of the quadtree, stored flat in [`Simulation::cells`].
#[derive(Clone, Copy, Debug)]
struct Cell {
    /// Top-left corner of the square this cell covers.
    min: Vec2,
    /// Half the side length of that square.
    half: f32,
    /// The nodes of this cell, as a range of [`Simulation::order`].
    start: u32,
    end: u32,
    /// Centre of mass and number of nodes below this cell.
    center: Vec2,
    mass: u32,
    /// First child in [`Simulation::cells`]; `child_count` of them follow.
    children: u32,
    child_count: u32,
}

#[derive(Clone, Debug)]
pub struct Simulation {
    params: LayoutParams,
    positions: Vec<Vec2>,
    velocities: Vec<Vec2>,
    pinned: Vec<Option<Vec2>>,
    edges: Vec<(u32, u32)>,
    degrees: Vec<u32>,
    alpha: f32,
    // Quadtree buffers, reused by every step; see `build_tree`.
    cells: Vec<Cell>,
    order: Vec<u32>,
    scratch: Vec<u32>,
}

impl Simulation {
    /// A simulation of `node_count` nodes placed on a spiral around the
    /// origin. Edges with an endpoint out of range and self-loops are dropped.
    pub fn new(node_count: usize, edges: &[(u32, u32)], params: LayoutParams) -> Self {
        Self::with_positions(vec![None; node_count], edges, params)
    }

    /// Like [`Simulation::new`], but nodes with `Some` position start there.
    /// Use it to keep the layout when the graph changes.
    pub fn with_positions(initial: Vec<Option<Vec2>>, edges: &[(u32, u32)], params: LayoutParams) -> Self {
        let node_count = initial.len();
        let positions =
            initial.into_iter().enumerate().map(|(i, position)| position.unwrap_or_else(|| spiral(i))).collect();
        let edges: Vec<(u32, u32)> = edges
            .iter()
            .copied()
            .filter(|&(a, b)| a != b && (a as usize) < node_count && (b as usize) < node_count)
            .collect();
        let mut degrees = vec![0u32; node_count];
        for &(a, b) in &edges {
            // The edges above are already known to be in range.
            if let Some(degree) = degrees.get_mut(a as usize) {
                *degree += 1;
            }
            if let Some(degree) = degrees.get_mut(b as usize) {
                *degree += 1;
            }
        }
        Self {
            params,
            positions,
            velocities: vec![Vec2::ZERO; node_count],
            pinned: vec![None; node_count],
            edges,
            degrees,
            alpha: 1.0,
            cells: Vec::new(),
            order: Vec::new(),
            scratch: Vec::new(),
        }
    }

    pub fn node_count(&self) -> usize {
        self.positions.len()
    }

    pub fn positions(&self) -> &[Vec2] {
        &self.positions
    }

    pub fn params(&self) -> LayoutParams {
        self.params
    }

    pub fn set_params(&mut self, params: LayoutParams) {
        self.params = params;
    }

    /// 1 when hot, falls towards 0 as the layout comes to rest.
    pub fn alpha(&self) -> f32 {
        self.alpha
    }

    pub fn is_settled(&self) -> bool {
        self.alpha < self.params.alpha_min
    }

    /// Raises `alpha` to at least `alpha` so the layout moves again.
    pub fn reheat(&mut self, alpha: f32) {
        self.alpha = self.alpha.max(alpha.clamp(0.0, 1.0));
    }

    /// Holds `node` at `position` until it is unpinned. Out-of-range nodes
    /// are ignored.
    pub fn pin(&mut self, node: u32, position: Vec2) {
        if let Some(pinned) = self.pinned.get_mut(node as usize) {
            *pinned = Some(position);
        }
    }

    pub fn unpin(&mut self, node: u32) {
        if let Some(pinned) = self.pinned.get_mut(node as usize) {
            *pinned = None;
        }
    }

    /// Advances the layout by one tick.
    pub fn step(&mut self) {
        let params = self.params;
        self.alpha -= self.alpha * params.alpha_decay;
        let alpha = self.alpha;

        self.build_tree();
        self.add_repulsion();

        for &(a, b) in &self.edges {
            let (a, b) = (a as usize, b as usize);
            // Edges are validated in the constructor, so both ends are there;
            // `get` only keeps the panic out.
            let (Some(&position_a), Some(&position_b), Some(&degree_a), Some(&degree_b)) =
                (self.positions.get(a), self.positions.get(b), self.degrees.get(a), self.degrees.get(b))
            else {
                continue;
            };
            let Ok([velocity_a, velocity_b]) = self.velocities.get_disjoint_mut([a, b]) else {
                continue;
            };
            let delta = position_b + *velocity_b - position_a - *velocity_a;
            let length = delta.length().max(1e-3);
            let strength = params.link_strength / degree_a.min(degree_b).max(1) as f32;
            let pull = delta * ((length - params.link_distance) / length * alpha * strength);
            // The better connected end moves less.
            let bias = degree_a as f32 / (degree_a + degree_b) as f32;
            *velocity_b -= pull * bias;
            *velocity_a += pull * (1.0 - bias);
        }

        for ((position, velocity), pinned) in self.positions.iter_mut().zip(&mut self.velocities).zip(&self.pinned) {
            if let Some(target) = *pinned {
                *position = target;
                *velocity = Vec2::ZERO;
            } else {
                *velocity -= *position * (params.center_strength * alpha);
                *velocity = *velocity * (1.0 - params.velocity_decay);
                *position += *velocity;
            }
        }
    }

    /// Adds the repulsion of every other node to the velocities, in Barnes-Hut
    /// approximation. The tree has to be built first.
    fn add_repulsion(&mut self) {
        let scale = self.params.repulsion * self.alpha;
        let theta2 = self.params.theta * self.params.theta;
        let (positions, cells, order) = (&self.positions, &self.cells, &self.order);
        // In tree order, which is spatial order: each node walks the cells its
        // neighbours just walked.
        for &node in order {
            let i = node as usize;
            if let Some(velocity) = self.velocities.get_mut(i) {
                *velocity += repulsion_at(positions, cells, order, i, scale, theta2);
            }
        }
    }

    /// Rebuilds the quadtree over the current positions, reusing its buffers.
    fn build_tree(&mut self) {
        self.cells.clear();
        self.order.clear();
        self.order.extend(0..self.positions.len() as u32);
        if self.positions.is_empty() {
            return;
        }
        self.fix_positions();

        let mut min = Vec2::new(f32::MAX, f32::MAX);
        let mut max = Vec2::new(f32::MIN, f32::MIN);
        for p in &self.positions {
            min = Vec2::new(min.x.min(p.x), min.y.min(p.y));
            max = Vec2::new(max.x.max(p.x), max.y.max(p.y));
        }
        let extent = (max.x - min.x).max(max.y - min.y);
        let half = if extent.is_finite() { extent * 0.5 } else { 0.0 };
        self.cells.push(Cell {
            min,
            half,
            start: 0,
            end: self.positions.len() as u32,
            center: Vec2::ZERO,
            mass: 0,
            children: 0,
            child_count: 0,
        });

        // Split one level at a time. The children of a cell are appended as one
        // contiguous group, so a parent only needs its first child and a count.
        let (mut level_start, mut level_end) = (0, 1);
        for _ in 0..MAX_DEPTH {
            if level_start == level_end {
                break;
            }
            let next_start = self.cells.len();
            for index in level_start..level_end {
                self.split(index);
            }
            level_start = next_start;
            level_end = self.cells.len();
        }

        // Bodies from the positions, then parents from their children:
        // children always come later in `cells`.
        for index in (0..self.cells.len()).rev() {
            let Some((center, mass)) = self.mass_of(index) else {
                continue;
            };
            if let Some(cell) = self.cells.get_mut(index) {
                cell.center = center;
                cell.mass = mass;
            }
        }
    }

    /// Centre of mass and number of nodes of cell `index`, summed from its
    /// nodes, or for a split cell from its children.
    fn mass_of(&self, index: usize) -> Option<(Vec2, u32)> {
        let cell = self.cells.get(index)?;
        if cell.child_count == 0 {
            let mut sum = Vec2::ZERO;
            for node in self.order.get(cell.start as usize..cell.end as usize)? {
                sum += *self.positions.get(*node as usize)?;
            }
            let mass = cell.end - cell.start;
            Some((if mass > 0 { sum / mass as f32 } else { cell.min }, mass))
        } else {
            let children = cell.children as usize;
            let mut sum = Vec2::ZERO;
            let mut mass = 0;
            for child in self.cells.get(children..children + cell.child_count as usize)? {
                sum += child.center * child.mass as f32;
                mass += child.mass;
            }
            Some((if mass > 0 { sum / mass as f32 } else { cell.min }, mass))
        }
    }

    /// Sorts the nodes of one cell into the quadrants they fall in, and adds a
    /// child cell for every quadrant that has nodes.
    fn split(&mut self, index: usize) {
        let Some(&cell) = self.cells.get(index) else {
            return;
        };
        if cell.end - cell.start <= 1 {
            return;
        }
        let half = cell.half * 0.5;
        // Positions too close together for the square to shrink any further
        // stay in one cell; the traversal then sums them node by node.
        if !half.is_finite() || half <= 0.0 || cell.min.x + half <= cell.min.x || cell.min.y + half <= cell.min.y {
            return;
        }
        let center = cell.min + Vec2::new(cell.half, cell.half);
        let (start, end) = (cell.start as usize, cell.end as usize);

        self.scratch.clear();
        let Some(nodes) = self.order.get(start..end) else {
            return;
        };
        self.scratch.extend_from_slice(nodes);

        let mut counts = [0u32; 4];
        for &node in &self.scratch {
            let Some(count) = self.quadrant_of(node, center).and_then(|quad| counts.get_mut(quad)) else {
                continue;
            };
            *count += 1;
        }
        let mut offsets = [0u32; 4];
        let mut next = cell.start;
        for (offset, &count) in offsets.iter_mut().zip(&counts) {
            *offset = next;
            next += count;
        }
        for &node in &self.scratch {
            let Some(offset) = self.quadrant_of(node, center).and_then(|quad| offsets.get_mut(quad)) else {
                continue;
            };
            let target = *offset as usize;
            *offset += 1;
            if let Some(slot) = self.order.get_mut(target) {
                *slot = node;
            }
        }

        let first_child = self.cells.len() as u32;
        let mut child_count = 0;
        let mut child_start = cell.start;
        for (quad, &count) in counts.iter().enumerate() {
            if count == 0 {
                continue;
            }
            let offset =
                Vec2::new(if quad & 1 == 0 { 0.0 } else { cell.half }, if quad & 2 == 0 { 0.0 } else { cell.half });
            self.cells.push(Cell {
                min: cell.min + offset,
                half,
                start: child_start,
                end: child_start + count,
                center: Vec2::ZERO,
                mass: 0,
                children: 0,
                child_count: 0,
            });
            child_start += count;
            child_count += 1;
        }
        if let Some(parent) = self.cells.get_mut(index) {
            parent.children = first_child;
            parent.child_count = child_count;
        }
    }

    /// Which quadrant of the square around `center` node `node` falls in, or
    /// `None` when there is no such node.
    fn quadrant_of(&self, node: u32, center: Vec2) -> Option<usize> {
        self.positions.get(node as usize).map(|&position| quadrant(position, center))
    }

    /// Replaces positions that are not finite, so the tree always fits in a
    /// finite square. Pinned nodes and initial positions arrive from outside.
    fn fix_positions(&mut self) {
        if self.positions.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
            for p in &mut self.positions {
                if !p.x.is_finite() || !p.y.is_finite() {
                    *p = Vec2::ZERO;
                }
            }
        }
    }
}

/// Which quadrant of the square around `center` a point falls in: bit 0 is x,
/// bit 1 is y, so the quadrant is also the offset of the child in that order.
fn quadrant(point: Vec2, center: Vec2) -> usize {
    usize::from(point.x >= center.x) | (usize::from(point.y >= center.y) << 1)
}

/// Barnes-Hut repulsion on node `i`: a far cell acts as one body at its centre
/// of mass, a near cell is opened. `theta2` is `params.theta` squared; 0 opens
/// every cell, which gives the exact pairwise sum.
fn repulsion_at(positions: &[Vec2], cells: &[Cell], order: &[u32], i: usize, scale: f32, theta2: f32) -> Vec2 {
    let Some(&position) = positions.get(i) else {
        return Vec2::ZERO;
    };
    let mut push = Vec2::ZERO;
    // No cell is deeper than `MAX_DEPTH`, so a path is opened at most that
    // often and leaves at most three siblings pending per level: never more
    // than `1 + 3 * MAX_DEPTH` entries, which is less than `STACK_LEN`. The
    // array starts zeroed and the root is cell 0, so `top` alone is the stack.
    let mut stack = [0u32; STACK_LEN];
    let mut top = 1;
    while top > 0 {
        top -= 1;
        // `top` counts the entries, so both lookups only keep the panic out.
        let Some(&index) = stack.get(top) else {
            break;
        };
        let Some(&cell) = cells.get(index as usize) else {
            break;
        };
        let delta = position - cell.center;
        let distance_squared = delta.length_squared();
        if cell.mass == 1 {
            push += delta * (scale * distance_squared.max(1.0).recip());
        } else if cell.child_count > 0 {
            let width = cell.half * 2.0;
            if width * width < theta2 * distance_squared {
                push += delta * ((scale * cell.mass as f32) * distance_squared.max(1.0).recip());
            } else {
                let children = cell.children as usize;
                for child in children..children + cell.child_count as usize {
                    let Some(slot) = stack.get_mut(top) else {
                        break;
                    };
                    *slot = child as u32;
                    top += 1;
                }
            }
        } else {
            // Too deep to split: sum the few nodes on the same spot one by one.
            for &node in order.get(cell.start as usize..cell.end as usize).into_iter().flatten() {
                let Some(&other) = positions.get(node as usize) else {
                    continue;
                };
                if node as usize != i {
                    push += pair_push(position, other, scale, i, node as usize);
                }
            }
        }
    }
    push
}

/// Repulsion of one node on another: the exact term of the pairwise sum.
fn pair_push(position: Vec2, other: Vec2, scale: f32, i: usize, j: usize) -> Vec2 {
    let delta = position - other;
    let distance_squared = delta.length_squared();
    if distance_squared >= MIN_DISTANCE_SQUARED {
        return delta * (scale / distance_squared.max(1.0));
    }
    // Coincident nodes have no direction to separate along; take one from the
    // pair of indices, so they always part and the result stays deterministic.
    let hash = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (j as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    let angle = (hash >> 40) as f32 * (std::f32::consts::TAU / 16_777_216.0);
    Vec2::new(angle.cos(), angle.sin()) * scale
}

/// Deterministic start position of node `i`: a sunflower spiral, which gives
/// every node its own spot without randomness.
fn spiral(i: usize) -> Vec2 {
    let radius = 10.0 * (0.5 + i as f32).sqrt();
    let angle = i as f32 * 2.399_963; // golden angle
    Vec2::new(radius * angle.cos(), radius * angle.sin())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(simulation: &mut Simulation) {
        for _ in 0..1000 {
            if simulation.is_settled() {
                return;
            }
            simulation.step();
        }
        panic!("did not settle");
    }

    #[test]
    fn linked_nodes_end_up_closer_than_unlinked_ones() {
        let mut simulation = Simulation::new(4, &[(0, 1)], LayoutParams::default());
        settle(&mut simulation);
        let p = simulation.positions();
        assert!(p.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
        let linked = (p[0] - p[1]).length();
        assert!(linked < (p[2] - p[3]).length());
        assert!(linked > 1.0, "repulsion keeps linked nodes apart");
    }

    #[test]
    fn is_deterministic() {
        let run = || {
            let mut simulation = Simulation::new(20, &[(0, 1), (1, 2), (5, 9)], LayoutParams::default());
            for _ in 0..50 {
                simulation.step();
            }
            simulation.positions().to_vec()
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn pinned_nodes_stay_and_reheat_restarts() {
        let mut simulation = Simulation::new(3, &[(0, 1), (1, 2)], LayoutParams::default());
        let target = Vec2::new(500.0, -200.0);
        simulation.pin(1, target);
        settle(&mut simulation);
        assert_eq!(simulation.positions()[1], target);
        simulation.unpin(1);
        simulation.reheat(0.5);
        assert!(!simulation.is_settled());
        simulation.step();
        assert_ne!(simulation.positions()[1], target);
    }

    #[test]
    fn bad_edges_and_nodes_are_ignored() {
        let mut simulation = Simulation::new(2, &[(0, 0), (0, 7), (1, 0)], LayoutParams::default());
        simulation.pin(9, Vec2::ZERO);
        simulation.unpin(9);
        simulation.step();
        assert_eq!(simulation.node_count(), 2);
        Simulation::new(0, &[], LayoutParams::default()).step();
    }

    #[test]
    fn non_finite_positions_do_not_poison_other_nodes() {
        let mut simulation = Simulation::with_positions(
            vec![Some(Vec2::new(f32::NAN, 1.)), Some(Vec2::ZERO)],
            &[],
            LayoutParams::default(),
        );
        simulation.set_params(LayoutParams { center_strength: 0.1, ..simulation.params() });
        assert_eq!(simulation.params().center_strength, 0.1);
        simulation.step();
        assert!(simulation.positions().iter().all(|p| p.x.is_finite() && p.y.is_finite()));
    }

    #[test]
    fn keeps_given_positions() {
        let at = Vec2::new(7.0, 8.0);
        let simulation = Simulation::with_positions(vec![Some(at), None], &[], LayoutParams::default());
        assert_eq!(simulation.positions()[0], at);
        assert_ne!(simulation.positions()[1], at);
    }

    /// The repulsion of every other node on node `i`, without any approximation.
    fn pairwise_push(positions: &[Vec2], i: usize, scale: f32) -> Vec2 {
        let mut push = Vec2::ZERO;
        for (j, &other) in positions.iter().enumerate() {
            if j != i {
                let delta = positions[i] - other;
                push += delta * (scale / delta.length_squared().max(1.0));
            }
        }
        push
    }

    /// A connected pseudo-random graph like a vault: every node links to
    /// earlier, popular nodes, which gives hubs. Deterministic, no randomness.
    fn pseudo_random_graph(node_count: u32, edges_per_node: u32) -> Vec<(u32, u32)> {
        let mut state = 0x2545_f491u32;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        let mut edges = Vec::with_capacity(node_count as usize * edges_per_node as usize);
        for source in 1..node_count {
            for _ in 0..edges_per_node {
                let target = (next() % source).min(next() % source);
                edges.push((source, target));
            }
        }
        edges
    }

    #[test]
    fn theta_zero_gives_the_exact_pairwise_forces() {
        let params = LayoutParams { theta: 0.0, ..LayoutParams::default() };
        let edges = pseudo_random_graph(300, 3);
        let mut simulation = Simulation::new(300, &edges, params);
        simulation.build_tree();
        simulation.add_repulsion();
        let scale = params.repulsion * simulation.alpha();
        for i in 0..simulation.node_count() {
            let expected = pairwise_push(simulation.positions(), i, scale);
            let got = simulation.velocities[i];
            assert!(
                (got - expected).length() <= 1e-3 * expected.length().max(1.0),
                "node {i}: {got:?} is not {expected:?}"
            );
        }
    }

    #[test]
    fn default_theta_is_close_to_the_exact_forces() {
        let edges = pseudo_random_graph(300, 3);
        let mut simulation = Simulation::new(300, &edges, LayoutParams::default());
        for _ in 0..100 {
            simulation.step();
        }
        simulation.build_tree();
        let theta2 = simulation.params.theta * simulation.params.theta;
        let scale = simulation.params.repulsion * simulation.alpha();
        let positions = simulation.positions();
        let (cells, order) = (&simulation.cells, &simulation.order);
        let mut error = 0.0f64;
        for i in 0..simulation.node_count() {
            let exact = repulsion_at(positions, cells, order, i, scale, 0.0).length();
            let approximate = repulsion_at(positions, cells, order, i, scale, theta2).length();
            error += f64::from((approximate - exact).abs() / exact.max(1e-3));
        }
        // The whole point of `theta`: a far cell stands in for its nodes.
        let error = error / simulation.node_count() as f64;
        assert!(error < 0.05, "mean force error {error}");
    }

    #[test]
    fn default_theta_stays_close_to_the_exact_layout() {
        let edges = pseudo_random_graph(300, 3);
        let run = |theta| {
            let params = LayoutParams { theta, ..LayoutParams::default() };
            let mut simulation = Simulation::new(300, &edges, params);
            for _ in 0..100 {
                simulation.step();
            }
            simulation.positions().to_vec()
        };
        let approximate = run(LayoutParams::default().theta);
        let exact = run(0.0);
        let spread = exact.iter().map(|p| p.length()).sum::<f32>() / exact.len() as f32;
        let error = approximate.iter().zip(&exact).map(|(a, b)| (*a - *b).length()).sum::<f32>() / exact.len() as f32;
        // The coarse default theta shifts where the layout settles by about a
        // tenth of its own size; it must not fall apart or drift further.
        assert!(error < 0.2 * spread, "mean error {error} over spread {spread}");
    }

    #[test]
    fn is_deterministic_on_a_large_graph() {
        let run = || {
            let edges = pseudo_random_graph(2000, 4);
            let mut simulation = Simulation::new(2000, &edges, LayoutParams::default());
            for _ in 0..10 {
                simulation.step();
            }
            simulation.positions().to_vec()
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn positions_stay_finite_under_abuse() {
        let cases: Vec<Simulation> = vec![
            // Nodes on the very same spot.
            Simulation::with_positions(vec![Some(Vec2::new(3.0, 4.0)); 12], &[(0, 1), (2, 3)], LayoutParams::default()),
            // One node with thousands of edges.
            Simulation::new(200, &(1..200).map(|node| (0u32, node)).collect::<Vec<_>>(), LayoutParams::default()),
            // A pinned node very far away.
            Simulation::new(50, &[(0, 1), (1, 2)], LayoutParams::default()),
            // The exact path, every step, on a graph with coincident nodes.
            Simulation::with_positions(
                vec![Some(Vec2::ZERO); 30],
                &[],
                LayoutParams { theta: 0.0, ..LayoutParams::default() },
            ),
            // Empty and single node.
            Simulation::new(0, &[], LayoutParams::default()),
            Simulation::new(1, &[], LayoutParams::default()),
        ];
        let mut cases = cases;
        cases[2].pin(3, Vec2::new(1e9, -1e9));
        for simulation in &mut cases {
            for _ in 0..100 {
                simulation.step();
            }
            assert!(simulation.positions().iter().all(|p| p.x.is_finite() && p.y.is_finite()));
        }
        // Coincident nodes are apart after the first steps and stay apart.
        let mut coincident =
            Simulation::with_positions(vec![Some(Vec2::new(3.0, 4.0)); 12], &[], LayoutParams::default());
        for _ in 0..20 {
            coincident.step();
        }
        let p = coincident.positions();
        for i in 0..p.len() {
            for j in i + 1..p.len() {
                assert!((p[i] - p[j]).length() > 1.0, "nodes {i} and {j} are still stacked: {:?} {:?}", p[i], p[j]);
            }
        }
    }

    #[test]
    fn two_thousand_nodes_settle_without_stacking() {
        let edges = pseudo_random_graph(2000, 4);
        let mut simulation = Simulation::new(2000, &edges, LayoutParams::default());
        settle(&mut simulation);
        assert!(simulation.is_settled());
        let p = simulation.positions();
        assert!(p.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
        let unique: std::collections::HashSet<(u32, u32)> = p.iter().map(|p| (p.x.to_bits(), p.y.to_bits())).collect();
        assert_eq!(unique.len(), p.len(), "two nodes share a position");
    }

    #[test]
    #[ignore = "benchmark: cargo test -p olivin-layout -- --ignored --nocapture"]
    fn bench_step_5000() {
        use std::time::Instant;

        let edges = pseudo_random_graph(5000, 4);
        let mut simulation = Simulation::new(5000, &edges, LayoutParams::default());
        for _ in 0..20 {
            simulation.step();
        }
        let mut total = 0.0f64;
        let mut max = 0.0f64;
        for _ in 0..100 {
            let started = Instant::now();
            simulation.step();
            let millis = started.elapsed().as_secs_f64() * 1000.0;
            total += millis;
            max = max.max(millis);
        }
        println!("bench_step_5000: mean {:.3} ms, max {:.3} ms over 100 steps", total / 100.0, max);
        assert!(total / 100.0 < 4.0, "mean step {:.3} ms is over 4 ms", total / 100.0);
    }
}
