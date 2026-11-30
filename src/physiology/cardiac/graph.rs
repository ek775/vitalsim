use std::time::Duration;

use petgraph::{algo::toposort, graph::DiGraph};

/// Identifier local to a cardiac conduction graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Pacemaker,
    ConductionTissue,
    WorkingMyocardium,
}

/// None indicates unmodeled electrical state, not an electrically silent cell.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ElectricalState {
    pub membrane_potential_mv: Option<f64>,
    pub last_activation: Option<Duration>,
    pub refractory_until: Option<Duration>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConductionNode {
    pub name: String,
    pub kind: NodeKind,
    /// Intrinsic automaticity; not inferred from the configured monitor HR.
    pub intrinsic_rate_bpm: Option<f64>,
    pub state: ElectricalState,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConductionConnection {
    pub from: NodeId,
    pub to: NodeId,
    /// None until conduction timing is explicitly modeled.
    pub delay: Option<Duration>,
}

/// Normal antegrade conduction scaffold, not a neuron network.
/// Specialized cardiomyocytes conduct impulses; reentry and escape rhythms
/// require future models beyond this directed acyclic topology.
#[derive(Debug, Clone, PartialEq)]
pub struct ConductionGraph {
    nodes: Vec<ConductionNode>,
    connections: Vec<ConductionConnection>,
    conduction_order: Vec<NodeId>,
}

impl ConductionGraph {
    pub fn nodes(&self) -> impl Iterator<Item = (NodeId, &ConductionNode)> {
        self.nodes
            .iter()
            .enumerate()
            .map(|(index, node)| (NodeId(index), node))
    }

    pub fn connections(&self) -> &[ConductionConnection] {
        &self.connections
    }

    pub fn node(&self, id: NodeId) -> Option<&ConductionNode> {
        self.nodes.get(id.0)
    }

    pub fn find(&self, name: &str) -> Option<NodeId> {
        self.nodes
            .iter()
            .position(|node| node.name == name)
            .map(NodeId)
    }

    /// Topological traversal order, not activation timestamps.
    pub fn conduction_order(&self) -> &[NodeId] {
        &self.conduction_order
    }

    pub(crate) fn adult() -> Self {
        use NodeKind::{ConductionTissue, Pacemaker, WorkingMyocardium};
        let mut graph = Self {
            nodes: Vec::new(),
            connections: Vec::new(),
            conduction_order: Vec::new(),
        };
        let sa = graph.add("sinoatrial node", Pacemaker);
        let atrial = graph.add("right atrial myocardium", WorkingMyocardium);
        let interatrial = graph.add("Bachmann bundle", ConductionTissue);
        let left_atrial = graph.add("left atrial myocardium", WorkingMyocardium);
        let av = graph.add("atrioventricular node", Pacemaker);
        let his = graph.add("His bundle", ConductionTissue);
        let right_bundle = graph.add("right bundle branch", ConductionTissue);
        let left_bundle = graph.add("left bundle branch", ConductionTissue);
        let right_purkinje = graph.add("right Purkinje network", ConductionTissue);
        let left_purkinje = graph.add("left Purkinje network", ConductionTissue);
        let right_ventricular = graph.add("right ventricular myocardium", WorkingMyocardium);
        let left_ventricular = graph.add("left ventricular myocardium", WorkingMyocardium);
        let septal = graph.add("ventricular septal myocardium", WorkingMyocardium);
        // Atrial propagation is lumped; no discrete insulated internodal tracts assumed.
        graph.path(&[sa, atrial, av, his]);
        graph.path(&[sa, interatrial, left_atrial, av]);
        graph.path(&[his, right_bundle, right_purkinje, right_ventricular]);
        graph.path(&[his, left_bundle]);
        for name in [
            "left anterior fascicle",
            "left posterior fascicle",
            "left septal fascicle",
        ] {
            let fascicle = graph.add(name, ConductionTissue);
            graph.path(&[left_bundle, fascicle, left_purkinje]);
        }
        graph.path(&[left_purkinje, left_ventricular]);
        graph.path(&[left_purkinje, septal]);
        let mut topology = DiGraph::<NodeId, ()>::new();
        let indices: Vec<_> = (0..graph.nodes.len())
            .map(|index| topology.add_node(NodeId(index)))
            .collect();
        for edge in &graph.connections {
            topology.add_edge(indices[edge.from.0], indices[edge.to.0], ());
        }
        graph.conduction_order = toposort(&topology, None)
            .expect("normal conduction topology must be acyclic")
            .into_iter()
            .map(|index| topology[index])
            .collect();
        tracing::debug!(
            nodes = graph.nodes.len(),
            connections = graph.connections.len(),
            "Conduction graph initialized"
        );
        graph
    }

    fn add(&mut self, name: &str, kind: NodeKind) -> NodeId {
        assert!(
            !self.nodes.iter().any(|node| node.name == name),
            "duplicate conduction node"
        );
        let id = NodeId(self.nodes.len());
        self.nodes.push(ConductionNode {
            name: name.into(),
            kind,
            intrinsic_rate_bpm: None,
            state: ElectricalState::default(),
        });
        id
    }

    fn path(&mut self, nodes: &[NodeId]) {
        for pair in nodes.windows(2) {
            self.connections.push(ConductionConnection {
                from: pair[0],
                to: pair[1],
                delay: None,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use petgraph::algo::has_path_connecting;

    #[test]
    fn sa_reaches_all_tissues_and_av_is_the_only_normal_path_to_ventricles() {
        let graph = ConductionGraph::adult();
        let mut topology = DiGraph::<(), ()>::new();
        let indices: Vec<_> = graph.nodes().map(|_| topology.add_node(())).collect();
        for edge in graph.connections() {
            topology.add_edge(indices[edge.from.0], indices[edge.to.0], ());
        }
        let sa = indices[graph.find("sinoatrial node").unwrap().0];
        for (id, node) in graph.nodes() {
            assert!(
                has_path_connecting(&topology, sa, indices[id.0], None),
                "{}",
                node.name
            );
            assert_eq!(node.state, ElectricalState::default());
            assert_eq!(node.intrinsic_rate_bpm, None);
        }
        for edge in graph.connections() {
            let from = graph
                .conduction_order()
                .iter()
                .position(|id| *id == edge.from)
                .unwrap();
            let to = graph
                .conduction_order()
                .iter()
                .position(|id| *id == edge.to)
                .unwrap();
            assert!(from < to);
            assert_eq!(edge.delay, None);
        }
        let mut blocked = DiGraph::<(), ()>::new();
        let indices: Vec<_> = graph.nodes().map(|_| blocked.add_node(())).collect();
        let av_id = graph.find("atrioventricular node").unwrap();
        for edge in graph
            .connections()
            .iter()
            .filter(|edge| edge.from != av_id && edge.to != av_id)
        {
            blocked.add_edge(indices[edge.from.0], indices[edge.to.0], ());
        }
        for name in [
            "His bundle",
            "left ventricular myocardium",
            "right ventricular myocardium",
            "ventricular septal myocardium",
        ] {
            assert!(!has_path_connecting(
                &blocked,
                indices[graph.find("sinoatrial node").unwrap().0],
                indices[graph.find(name).unwrap().0],
                None
            ));
        }
    }
}
