/// Identifier local to a respiratory graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LungSide {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LungLobe {
    LeftUpper,
    LeftLower,
    RightUpper,
    RightMiddle,
    RightLower,
}

impl LungLobe {
    pub fn side(self) -> LungSide {
        match self {
            Self::LeftUpper | Self::LeftLower => LungSide::Left,
            Self::RightUpper | Self::RightMiddle | Self::RightLower => LungSide::Right,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Environment,
    ConductingAirway,
    RespiratoryAirway,
    Alveoli(LungLobe),
    PulmonaryArterialBlood(LungSide),
    PulmonaryCapillaryBlood(LungLobe),
    PulmonaryVenousBlood(LungSide),
}

/// Partial pressures in mmHg; blood saturation is a separate future model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GasPressures {
    pub oxygen: f64,
    pub carbon_dioxide: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RespiratoryNode {
    pub name: String,
    pub kind: NodeKind,
    /// None until a gas-state model initializes this compartment.
    pub gas_pressures: Option<GasPressures>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gas {
    Oxygen,
    CarbonDioxide,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Transport {
    /// Positive toward the alveoli, negative during expiration.
    Airflow { flow_l_s: Option<f64> },
    /// Directed arterial-to-capillary-to-venous blood flow.
    Perfusion { flow_l_min: Option<f64> },
    /// Positive in the edge's direction; not an airway or blood-flow connection.
    GasExchange {
        gas: Gas,
        transfer_mmol_s: Option<f64>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct RespiratoryConnection {
    pub from: NodeId,
    pub to: NodeId,
    pub transport: Transport,
}

/// Adult airway tree and five lumped alveolar-capillary exchange units.
/// Topology is read-only; transport and gas states are not modeled yet.
#[derive(Debug, Clone, PartialEq)]
pub struct RespiratoryGraph {
    nodes: Vec<RespiratoryNode>,
    connections: Vec<RespiratoryConnection>,
}

impl RespiratoryGraph {
    pub fn nodes(&self) -> impl Iterator<Item = (NodeId, &RespiratoryNode)> {
        self.nodes
            .iter()
            .enumerate()
            .map(|(index, node)| (NodeId(index), node))
    }

    pub fn connections(&self) -> &[RespiratoryConnection] {
        &self.connections
    }

    pub fn node(&self, id: NodeId) -> Option<&RespiratoryNode> {
        self.nodes.get(id.0)
    }

    pub fn find(&self, name: &str) -> Option<NodeId> {
        self.nodes
            .iter()
            .position(|node| node.name == name)
            .map(NodeId)
    }

    pub(crate) fn adult() -> Self {
        use NodeKind::{ConductingAirway, Environment, RespiratoryAirway};
        let mut graph = Self {
            nodes: Vec::new(),
            connections: Vec::new(),
        };
        let environment = graph.add("environment", Environment);
        let nose = graph.add("nasal cavity", ConductingAirway);
        let mouth = graph.add("oral cavity", ConductingAirway);
        let nasopharynx = graph.add("nasopharynx", ConductingAirway);
        let oropharynx = graph.add("oropharynx", ConductingAirway);
        let laryngopharynx = graph.add("laryngopharynx", ConductingAirway);
        let larynx = graph.add("larynx", ConductingAirway);
        let trachea = graph.add("trachea", ConductingAirway);
        let carina = graph.add("carina", ConductingAirway);
        graph.airway(&[environment, nose, nasopharynx, oropharynx]);
        graph.airway(&[
            environment,
            mouth,
            oropharynx,
            laryngopharynx,
            larynx,
            trachea,
            carina,
        ]);
        for (side, side_name, lobes) in [
            (
                LungSide::Left,
                "left",
                &[
                    (LungLobe::LeftUpper, "upper"),
                    (LungLobe::LeftLower, "lower"),
                ][..],
            ),
            (
                LungSide::Right,
                "right",
                &[
                    (LungLobe::RightUpper, "upper"),
                    (LungLobe::RightMiddle, "middle"),
                    (LungLobe::RightLower, "lower"),
                ][..],
            ),
        ] {
            let main = graph.add(&format!("{side_name} main bronchus"), ConductingAirway);
            let intermediate = if side == LungSide::Right {
                let id = graph.add("right bronchus intermedius", ConductingAirway);
                graph.airway(&[main, id]);
                Some(id)
            } else {
                None
            };
            let arterial = graph.add(
                &format!("{side_name} pulmonary arterial blood"),
                NodeKind::PulmonaryArterialBlood(side),
            );
            let venous = graph.add(
                &format!("{side_name} pulmonary venous blood"),
                NodeKind::PulmonaryVenousBlood(side),
            );
            graph.airway(&[carina, main]);
            for &(lobe, lobe_name) in lobes {
                let prefix = format!("{side_name} {lobe_name}");
                let lobar = graph.add(&format!("{prefix} lobar bronchus"), ConductingAirway);
                let segmental = graph.add(&format!("{prefix} segmental bronchi"), ConductingAirway);
                let bronchioles = graph.add(
                    &format!("{prefix} conducting bronchioles"),
                    ConductingAirway,
                );
                let terminal =
                    graph.add(&format!("{prefix} terminal bronchioles"), ConductingAirway);
                let respiratory = graph.add(
                    &format!("{prefix} respiratory bronchioles"),
                    RespiratoryAirway,
                );
                let ducts = graph.add(&format!("{prefix} alveolar ducts"), RespiratoryAirway);
                let alveoli = graph.add(&format!("{prefix} alveoli"), NodeKind::Alveoli(lobe));
                let capillary = graph.add(
                    &format!("{prefix} pulmonary capillary blood"),
                    NodeKind::PulmonaryCapillaryBlood(lobe),
                );
                let source = match lobe {
                    LungLobe::RightMiddle | LungLobe::RightLower => {
                        intermediate.expect("right bronchus intermedius exists")
                    }
                    _ => main,
                };
                graph.airway(&[
                    source,
                    lobar,
                    segmental,
                    bronchioles,
                    terminal,
                    respiratory,
                    ducts,
                    alveoli,
                ]);
                graph.connect(
                    arterial,
                    capillary,
                    Transport::Perfusion { flow_l_min: None },
                );
                graph.connect(capillary, venous, Transport::Perfusion { flow_l_min: None });
                graph.connect(
                    alveoli,
                    capillary,
                    Transport::GasExchange {
                        gas: Gas::Oxygen,
                        transfer_mmol_s: None,
                    },
                );
                graph.connect(
                    capillary,
                    alveoli,
                    Transport::GasExchange {
                        gas: Gas::CarbonDioxide,
                        transfer_mmol_s: None,
                    },
                );
            }
        }
        tracing::debug!(
            nodes = graph.nodes.len(),
            connections = graph.connections.len(),
            "Respiratory graph initialized"
        );
        graph
    }

    fn add(&mut self, name: &str, kind: NodeKind) -> NodeId {
        assert!(
            !self.nodes.iter().any(|node| node.name == name),
            "duplicate respiratory node"
        );
        let id = NodeId(self.nodes.len());
        self.nodes.push(RespiratoryNode {
            name: name.into(),
            kind,
            gas_pressures: None,
        });
        id
    }

    fn connect(&mut self, from: NodeId, to: NodeId, transport: Transport) {
        self.connections.push(RespiratoryConnection {
            from,
            to,
            transport,
        });
    }

    fn airway(&mut self, nodes: &[NodeId]) {
        for pair in nodes.windows(2) {
            self.connect(pair[0], pair[1], Transport::Airflow { flow_l_s: None });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use petgraph::{
        algo::{has_path_connecting, toposort},
        graph::DiGraph,
    };

    #[test]
    fn airflow_reaches_every_lobe_through_nasal_and_oral_routes_without_entering_blood() {
        let graph = RespiratoryGraph::adult();
        let mut airflow = DiGraph::<(), ()>::new();
        let indices: Vec<_> = graph.nodes().map(|_| airflow.add_node(())).collect();
        for edge in graph.connections() {
            if let Transport::Airflow { flow_l_s } = edge.transport {
                assert_eq!(flow_l_s, None);
                assert!(matches!(
                    graph.node(edge.from).unwrap().kind,
                    NodeKind::Environment
                        | NodeKind::ConductingAirway
                        | NodeKind::RespiratoryAirway
                ));
                assert!(matches!(
                    graph.node(edge.to).unwrap().kind,
                    NodeKind::ConductingAirway | NodeKind::RespiratoryAirway | NodeKind::Alveoli(_)
                ));
                airflow.add_edge(indices[edge.from.0], indices[edge.to.0], ());
            }
        }
        assert!(toposort(&airflow, None).is_ok());
        let alveoli: Vec<_> = graph
            .nodes()
            .filter(|(_, node)| matches!(node.kind, NodeKind::Alveoli(_)))
            .collect();
        assert_eq!(alveoli.len(), 5);
        for (id, _) in alveoli {
            for source in ["environment", "nasal cavity", "oral cavity"] {
                assert!(has_path_connecting(
                    &airflow,
                    indices[graph.find(source).unwrap().0],
                    indices[id.0],
                    None
                ));
            }
        }
        assert!(graph.nodes().all(|(_, node)| node.gas_pressures.is_none()));
    }

    #[test]
    fn every_exchange_unit_has_matching_blood_supply_and_directional_gas_connections() {
        let graph = RespiratoryGraph::adult();
        for (id, node) in graph.nodes() {
            if let NodeKind::Alveoli(lobe) = node.kind {
                let (capillary, _) = graph
                    .nodes()
                    .find(|(_, node)| node.kind == NodeKind::PulmonaryCapillaryBlood(lobe))
                    .unwrap();
                assert!(graph.connections().iter().any(|edge| edge.from == id
                    && edge.to == capillary
                    && edge.transport
                        == Transport::GasExchange {
                            gas: Gas::Oxygen,
                            transfer_mmol_s: None
                        }));
                assert!(graph.connections().iter().any(|edge| edge.from == capillary
                    && edge.to == id
                    && edge.transport
                        == Transport::GasExchange {
                            gas: Gas::CarbonDioxide,
                            transfer_mmol_s: None
                        }));
                assert!(graph.connections().iter().any(|edge| edge.to == capillary
                    && graph.node(edge.from).unwrap().kind
                        == NodeKind::PulmonaryArterialBlood(lobe.side())
                    && matches!(edge.transport, Transport::Perfusion { .. })));
                assert!(graph.connections().iter().any(|edge| edge.from == capillary
                    && graph.node(edge.to).unwrap().kind
                        == NodeKind::PulmonaryVenousBlood(lobe.side())
                    && matches!(edge.transport, Transport::Perfusion { .. })));
            }
        }
        assert_eq!(
            graph
                .connections()
                .iter()
                .filter(|edge| matches!(edge.transport, Transport::GasExchange { .. }))
                .count(),
            10
        );
    }
}
