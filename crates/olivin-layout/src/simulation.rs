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

#[derive(Clone, Debug)]
pub struct Simulation {
    params: LayoutParams,
    positions: Vec<Vec2>,
    velocities: Vec<Vec2>,
    pinned: Vec<Option<Vec2>>,
    edges: Vec<(u32, u32)>,
    degrees: Vec<u32>,
    alpha: f32,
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
            degrees[a as usize] += 1;
            degrees[b as usize] += 1;
        }
        Self {
            params,
            positions,
            velocities: vec![Vec2::ZERO; node_count],
            pinned: vec![None; node_count],
            edges,
            degrees,
            alpha: 1.0,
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

        // shortcut: O(n²) repulsion, fine up to a few hundred nodes; replace
        // with a Barnes-Hut quadtree (params.theta) for real vaults.
        for i in 0..self.positions.len() {
            let mut push = Vec2::ZERO;
            for j in 0..self.positions.len() {
                if i != j {
                    let delta = self.positions[i] - self.positions[j];
                    push += delta * (params.repulsion * alpha / delta.length_squared().max(1.0));
                }
            }
            self.velocities[i] += push;
        }

        for &(a, b) in &self.edges {
            let (a, b) = (a as usize, b as usize);
            let delta = self.positions[b] + self.velocities[b] - self.positions[a] - self.velocities[a];
            let length = delta.length().max(1e-3);
            let strength = params.link_strength / self.degrees[a].min(self.degrees[b]).max(1) as f32;
            let pull = delta * ((length - params.link_distance) / length * alpha * strength);
            // The better connected end moves less.
            let bias = self.degrees[a] as f32 / (self.degrees[a] + self.degrees[b]) as f32;
            self.velocities[b] -= pull * bias;
            self.velocities[a] += pull * (1.0 - bias);
        }

        for i in 0..self.positions.len() {
            if let Some(position) = self.pinned[i] {
                self.positions[i] = position;
                self.velocities[i] = Vec2::ZERO;
            } else {
                self.velocities[i] -= self.positions[i] * (params.center_strength * alpha);
                self.velocities[i] = self.velocities[i] * (1.0 - params.velocity_decay);
                self.positions[i] += self.velocities[i];
            }
        }
    }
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
    fn keeps_given_positions() {
        let at = Vec2::new(7.0, 8.0);
        let simulation = Simulation::with_positions(vec![Some(at), None], &[], LayoutParams::default());
        assert_eq!(simulation.positions()[0], at);
        assert_ne!(simulation.positions()[1], at);
    }
}
