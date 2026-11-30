use petgraph::{algo::toposort, graph::DiGraph};

/// Stable identifier within one circulatory graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Artery,
    Vein,
    Organ,
    HeartChamber,
}

/// An organ node represents its vascular bed, not the whole organ's physiology.
#[derive(Debug, Clone, PartialEq)]
pub struct BloodNode {
    pub name: String,
    pub kind: NodeKind,
    pub flow_l_min: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BloodConnection {
    pub from: NodeId,
    pub to: NodeId,
    pub flow_l_min: f64,
}

/// Directed, adult anatomical scaffold with a closed systemic/pulmonary loop.
/// Topology is immutable through the public API.
#[derive(Debug, Clone, PartialEq)]
pub struct CirculatoryGraph {
    nodes: Vec<BloodNode>,
    connections: Vec<BloodConnection>,
    left_ventricle: NodeId,
    flow_order: Vec<NodeId>,
    outgoing: Vec<Vec<usize>>,
}

impl CirculatoryGraph {
    pub fn nodes(&self) -> impl Iterator<Item = (NodeId, &BloodNode)> {
        self.nodes
            .iter()
            .enumerate()
            .map(|(index, node)| (NodeId(index), node))
    }

    pub fn connections(&self) -> &[BloodConnection] {
        &self.connections
    }

    pub fn node(&self, id: NodeId) -> Option<&BloodNode> {
        self.nodes.get(id.0)
    }

    pub fn find(&self, name: &str) -> Option<NodeId> {
        self.nodes
            .iter()
            .position(|node| node.name == name)
            .map(NodeId)
    }

    pub(crate) fn adult() -> Self {
        use NodeKind::{Artery, HeartChamber, Organ, Vein};
        let mut graph = Self {
            nodes: Vec::new(),
            connections: Vec::new(),
            left_ventricle: NodeId(0),
            flow_order: Vec::new(),
            outgoing: Vec::new(),
        };
        let lv = graph.add("left ventricle", HeartChamber);
        let la = graph.add("left atrium", HeartChamber);
        let ra = graph.add("right atrium", HeartChamber);
        let rv = graph.add("right ventricle", HeartChamber);
        let ascending = graph.add("ascending aorta", Artery);
        let arch = graph.add("aortic arch", Artery);
        let thoracic = graph.add("descending thoracic aorta", Artery);
        let abdominal = graph.add("abdominal aorta", Artery);
        let svc = graph.add("superior vena cava", Vein);
        let ivc = graph.add("inferior vena cava", Vein);
        let pulmonary = graph.add("pulmonary trunk", Artery);
        graph.path(&[lv, ascending, arch, thoracic, abdominal]);
        graph.path(&[svc, ra, rv, pulmonary]);
        graph.path(&[ivc, ra]);
        graph.path(&[la, lv]);

        let coronary_sinus = graph.add("coronary sinus", Vein);
        graph.connect(coronary_sinus, ra);
        for side in ["left", "right"] {
            let artery = graph.add(&format!("{side} coronary artery"), Artery);
            let myocardium = graph.add(&format!("{side} myocardial vascular bed"), Organ);
            let vein = graph.add(&format!("{side} cardiac veins"), Vein);
            graph.path(&[ascending, artery]);
            graph.path(&[myocardium, vein, coronary_sinus]);
            let branches: &[&str] = if side == "left" {
                &["left anterior descending artery", "left circumflex artery"]
            } else {
                &["right marginal artery", "posterior descending artery"]
            };
            for name in branches {
                let branch = graph.add(name, Artery);
                graph.path(&[artery, branch, myocardium]);
            }
            let artery = graph.add(&format!("{side} pulmonary artery"), Artery);
            let lung = graph.add(&format!("{side} lung"), Organ);
            graph.path(&[pulmonary, artery, lung]);
            for position in ["superior", "inferior"] {
                let vein = graph.add(&format!("{side} {position} pulmonary vein"), Vein);
                graph.path(&[lung, vein, la]);
            }
        }

        let brachiocephalic = graph.add("brachiocephalic trunk", Artery);
        graph.connect(arch, brachiocephalic);
        let brain = graph.add("brain", Organ);
        let basilar = graph.add("basilar artery", Artery);
        graph.connect(basilar, brain);
        let azygos = graph.add("azygos vein", Vein);
        let hemiazygos = graph.add("hemiazygos vein", Vein);
        graph.path(&[hemiazygos, azygos, svc]);
        for side in ["left", "right"] {
            let source = if side == "right" {
                brachiocephalic
            } else {
                arch
            };
            let common = graph.add(&format!("{side} common carotid artery"), Artery);
            let internal = graph.add(&format!("{side} internal carotid artery"), Artery);
            let external = graph.add(&format!("{side} external carotid artery"), Artery);
            let head = graph.add(&format!("{side} head and neck"), Organ);
            let thyroid = graph.add(&format!("{side} thyroid vascular bed"), Organ);
            let jugular = graph.add(&format!("{side} internal jugular vein"), Vein);
            let external_jugular = graph.add(&format!("{side} external jugular vein"), Vein);
            let brachiocephalic_vein = graph.add(&format!("{side} brachiocephalic vein"), Vein);
            let subclavian = graph.add(&format!("{side} subclavian artery"), Artery);
            let subclavian_vein = graph.add(&format!("{side} subclavian vein"), Vein);
            let vertebral = graph.add(&format!("{side} vertebral artery"), Artery);
            let vertebral_vein = graph.add(&format!("{side} vertebral vein"), Vein);
            graph.path(&[
                source,
                common,
                internal,
                brain,
                jugular,
                brachiocephalic_vein,
                svc,
            ]);
            graph.path(&[
                common,
                external,
                head,
                external_jugular,
                subclavian_vein,
                brachiocephalic_vein,
            ]);
            graph.path(&[external, thyroid, jugular]);
            graph.path(&[source, subclavian, vertebral, basilar]);
            graph.path(&[brain, vertebral_vein, brachiocephalic_vein]);

            let axillary = graph.add(&format!("{side} axillary artery"), Artery);
            let brachial = graph.add(&format!("{side} brachial artery"), Artery);
            let axillary_vein = graph.add(&format!("{side} axillary vein"), Vein);
            let brachial_vein = graph.add(&format!("{side} brachial veins"), Vein);
            let arm = graph.add(&format!("{side} upper arm"), Organ);
            let hand = graph.add(&format!("{side} forearm and hand"), Organ);
            let skin = graph.add(&format!("{side} upper limb skin"), Organ);
            graph.path(&[
                subclavian,
                axillary,
                brachial,
                arm,
                brachial_vein,
                axillary_vein,
                subclavian_vein,
            ]);
            graph.path(&[brachial, skin, axillary_vein]);
            for branch in ["radial", "ulnar"] {
                let artery = graph.add(&format!("{side} {branch} artery"), Artery);
                let vein = graph.add(&format!("{side} {branch} veins"), Vein);
                graph.path(&[brachial, artery, hand, vein, brachial_vein]);
            }
            for branch in ["cephalic", "basilic"] {
                let vein = graph.add(&format!("{side} {branch} vein"), Vein);
                graph.path(&[hand, vein, axillary_vein]);
            }
            let intercostal = graph.add(&format!("{side} intercostal arteries"), Artery);
            let chest = graph.add(&format!("{side} chest wall"), Organ);
            let vein = graph.add(&format!("{side} intercostal veins"), Vein);
            let destination = if side == "left" { hemiazygos } else { azygos };
            graph.path(&[thoracic, intercostal, chest, vein, destination]);
            let internal_thoracic = graph.add(&format!("{side} internal thoracic artery"), Artery);
            let internal_thoracic_vein = graph.add(&format!("{side} internal thoracic vein"), Vein);
            graph.path(&[
                subclavian,
                internal_thoracic,
                chest,
                internal_thoracic_vein,
                brachiocephalic_vein,
            ]);
            let bronchial = graph.add(&format!("{side} bronchial arteries"), Artery);
            let airways = graph.add(&format!("{side} bronchial vascular bed"), Organ);
            let bronchial_vein = graph.add(&format!("{side} bronchial veins"), Vein);
            // Systemic bronchial supply is distinct from pulmonary gas-exchange flow.
            graph.path(&[thoracic, bronchial, airways, bronchial_vein, destination]);
        }

        let celiac = graph.add("celiac trunk", Artery);
        let portal = graph.add("hepatic portal vein", Vein);
        let liver = graph.add("liver", Organ);
        let hepatic_vein = graph.add("hepatic veins", Vein);
        let common_hepatic = graph.add("common hepatic artery", Artery);
        let hepatic = graph.add("proper hepatic artery", Artery);
        let splenic = graph.add("splenic artery", Artery);
        let splenic_vein = graph.add("splenic vein", Vein);
        graph.path(&[
            abdominal,
            celiac,
            common_hepatic,
            hepatic,
            liver,
            hepatic_vein,
            ivc,
        ]);
        graph.path(&[portal, liver]);
        graph.connect(celiac, splenic);
        graph.connect(splenic_vein, portal);
        for (name, artery, vein) in [
            ("spleen", splenic, splenic_vein),
            ("pancreas", splenic, splenic_vein),
            ("gallbladder", hepatic, portal),
        ] {
            let organ = graph.add(name, Organ);
            graph.path(&[artery, organ, vein]);
        }
        let gastric = graph.add("left gastric artery", Artery);
        let stomach = graph.add("stomach", Organ);
        let gastric_vein = graph.add("gastric veins", Vein);
        graph.path(&[celiac, gastric, stomach, gastric_vein, portal]);
        let superior = graph.add("superior mesenteric artery", Artery);
        let superior_vein = graph.add("superior mesenteric vein", Vein);
        let inferior = graph.add("inferior mesenteric artery", Artery);
        let inferior_vein = graph.add("inferior mesenteric vein", Vein);
        graph.path(&[abdominal, superior]);
        graph.path(&[abdominal, inferior]);
        graph.path(&[superior_vein, portal]);
        graph.path(&[inferior_vein, splenic_vein]);
        for (name, artery, vein) in [
            ("small intestine", superior, superior_vein),
            ("proximal large intestine", superior, superior_vein),
            ("distal large intestine", inferior, inferior_vein),
        ] {
            let organ = graph.add(name, Organ);
            graph.path(&[artery, organ, vein]);
        }

        for side in ["left", "right"] {
            let renal = graph.add(&format!("{side} renal artery"), Artery);
            let renal_vein = graph.add(&format!("{side} renal vein"), Vein);
            let kidney = graph.add(&format!("{side} kidney"), Organ);
            graph.path(&[abdominal, renal, kidney, renal_vein, ivc]);
            for organ in ["adrenal gland", "gonad"] {
                let artery = graph.add(&format!("{side} {organ} arteries"), Artery);
                let bed = graph.add(&format!("{side} {organ}"), Organ);
                let vein = graph.add(&format!("{side} {organ} vein"), Vein);
                let destination = if side == "left" { renal_vein } else { ivc };
                graph.path(&[abdominal, artery, bed, vein, destination]);
            }
            let lumbar = graph.add(&format!("{side} lumbar arteries"), Artery);
            let back = graph.add(&format!("{side} back and spinal vascular bed"), Organ);
            let lumbar_vein = graph.add(&format!("{side} lumbar veins"), Vein);
            graph.path(&[abdominal, lumbar, back, lumbar_vein, ivc]);
            let common = graph.add(&format!("{side} common iliac artery"), Artery);
            let common_vein = graph.add(&format!("{side} common iliac vein"), Vein);
            let internal = graph.add(&format!("{side} internal iliac artery"), Artery);
            let internal_vein = graph.add(&format!("{side} internal iliac vein"), Vein);
            let external = graph.add(&format!("{side} external iliac artery"), Artery);
            let external_vein = graph.add(&format!("{side} external iliac vein"), Vein);
            graph.path(&[abdominal, common, internal]);
            graph.path(&[common, external]);
            graph.path(&[internal_vein, common_vein, ivc]);
            graph.path(&[external_vein, common_vein]);
            for name in [
                "urinary bladder",
                "pelvic reproductive organs",
                "pelvic tissues",
            ] {
                let organ = graph.add(&format!("{side} {name} vascular bed"), Organ);
                graph.path(&[internal, organ, internal_vein]);
            }
            let femoral = graph.add(&format!("{side} femoral artery"), Artery);
            let profunda = graph.add(&format!("{side} deep femoral artery"), Artery);
            let popliteal = graph.add(&format!("{side} popliteal artery"), Artery);
            let femoral_vein = graph.add(&format!("{side} femoral vein"), Vein);
            let popliteal_vein = graph.add(&format!("{side} popliteal vein"), Vein);
            let thigh = graph.add(&format!("{side} thigh"), Organ);
            let foot = graph.add(&format!("{side} lower leg and foot"), Organ);
            let skin = graph.add(&format!("{side} lower limb skin"), Organ);
            graph.path(&[
                external,
                femoral,
                profunda,
                thigh,
                femoral_vein,
                external_vein,
            ]);
            graph.path(&[femoral, skin, femoral_vein]);
            graph.path(&[femoral, popliteal]);
            graph.path(&[popliteal_vein, femoral_vein]);
            for branch in ["anterior tibial", "posterior tibial", "fibular"] {
                let artery = graph.add(&format!("{side} {branch} artery"), Artery);
                let vein = graph.add(&format!("{side} {branch} veins"), Vein);
                graph.path(&[popliteal, artery, foot, vein, popliteal_vein]);
            }
            let great = graph.add(&format!("{side} great saphenous vein"), Vein);
            let small = graph.add(&format!("{side} small saphenous vein"), Vein);
            graph.path(&[foot, great, femoral_vein]);
            graph.path(&[foot, small, popliteal_vein]);
        }
        graph.prepare_flow_order();
        tracing::debug!(
            nodes = graph.nodes.len(),
            connections = graph.connections.len(),
            "Circulatory graph initialized"
        );
        graph
    }

    fn add(&mut self, name: &str, kind: NodeKind) -> NodeId {
        assert!(
            !self.nodes.iter().any(|node| node.name == name),
            "duplicate anatomical node"
        );
        let id = NodeId(self.nodes.len());
        self.nodes.push(BloodNode {
            name: name.into(),
            kind,
            flow_l_min: 0.0,
        });
        id
    }

    fn connect(&mut self, from: NodeId, to: NodeId) {
        if !self
            .connections
            .iter()
            .any(|edge| edge.from == from && edge.to == to)
        {
            self.connections.push(BloodConnection {
                from,
                to,
                flow_l_min: 0.0,
            });
        }
    }

    fn path(&mut self, nodes: &[NodeId]) {
        for pair in nodes.windows(2) {
            self.connect(pair[0], pair[1]);
        }
    }

    fn prepare_flow_order(&mut self) {
        // Cut only the left-atrium return edge to order one complete circuit.
        let mut topology = DiGraph::<NodeId, ()>::new();
        self.outgoing = vec![Vec::new(); self.nodes.len()];
        let indices: Vec<_> = (0..self.nodes.len())
            .map(|index| topology.add_node(NodeId(index)))
            .collect();
        for (index, edge) in self.connections.iter().enumerate() {
            self.outgoing[edge.from.0].push(index);
            if edge.to != self.left_ventricle {
                topology.add_edge(indices[edge.from.0], indices[edge.to.0], ());
            }
        }
        self.flow_order = toposort(&topology, None)
            .expect("circulatory topology has an unexpected cycle")
            .into_iter()
            .map(|index| topology[index])
            .collect();
    }

    /// Placeholder steady flow allocation; no pressure/resistance dynamics yet.
    pub(crate) fn refresh(&mut self, cardiac_output: f64) {
        for node in &mut self.nodes {
            node.flow_l_min = 0.0;
        }
        self.nodes[self.left_ventricle.0].flow_l_min = cardiac_output;
        for &id in &self.flow_order {
            let count = self.outgoing[id.0].len();
            assert!(count > 0, "circulatory node has no outflow");
            let flow = self.nodes[id.0].flow_l_min / count as f64;
            for &index in &self.outgoing[id.0] {
                let edge = &mut self.connections[index];
                edge.flow_l_min = flow;
                if edge.to != self.left_ventricle {
                    self.nodes[edge.to.0].flow_l_min += flow;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[test]
    fn topology_covers_major_circuits_and_every_node_is_on_a_closed_path() {
        let graph = CirculatoryGraph::adult();
        assert!(graph.nodes.len() > 150);
        for name in [
            "brain",
            "left lung",
            "right kidney",
            "liver",
            "hepatic portal vein",
            "left coronary artery",
            "right internal carotid artery",
            "left femoral vein",
            "right great saphenous vein",
            "small intestine",
            "spleen",
            "pancreas",
        ] {
            assert!(graph.find(name).is_some(), "{name}");
        }
        for start in 0..graph.nodes.len() {
            let mut visited = vec![false; graph.nodes.len()];
            let mut ready = VecDeque::from([NodeId(start)]);
            while let Some(id) = ready.pop_front() {
                if visited[id.0] {
                    continue;
                }
                visited[id.0] = true;
                for edge in graph.connections.iter().filter(|edge| edge.from == id) {
                    ready.push_back(edge.to);
                }
            }
            assert!(
                visited.iter().all(|value| *value),
                "disconnected node {start}"
            );
        }
    }

    #[test]
    fn graph_flow_conserves_cardiac_output_at_every_node() {
        let mut graph = CirculatoryGraph::adult();
        for co in [0.0, 5.0, 12.0] {
            graph.refresh(co);
            for (id, node) in graph.nodes() {
                let incoming: f64 = graph
                    .connections
                    .iter()
                    .filter(|edge| edge.to == id)
                    .map(|edge| edge.flow_l_min)
                    .sum();
                let outgoing: f64 = graph
                    .connections
                    .iter()
                    .filter(|edge| edge.from == id)
                    .map(|edge| edge.flow_l_min)
                    .sum();
                assert!((incoming - node.flow_l_min).abs() < 1e-10, "{}", node.name);
                assert!((outgoing - node.flow_l_min).abs() < 1e-10, "{}", node.name);
            }
            let ra = graph.node(graph.find("right atrium").unwrap()).unwrap();
            let la = graph.node(graph.find("left atrium").unwrap()).unwrap();
            assert!((ra.flow_l_min - co).abs() < 1e-10);
            assert!((la.flow_l_min - co).abs() < 1e-10);
        }
    }

    #[test]
    fn intestinal_return_passes_through_liver_and_pulmonary_veins_return_to_left_atrium() {
        let graph = CirculatoryGraph::adult();
        for (from, to) in [
            ("small intestine", "superior mesenteric vein"),
            ("superior mesenteric vein", "hepatic portal vein"),
            ("hepatic portal vein", "liver"),
            ("liver", "hepatic veins"),
            ("left superior pulmonary vein", "left atrium"),
        ] {
            assert!(
                graph
                    .connections
                    .iter()
                    .any(|edge| Some(edge.from) == graph.find(from)
                        && Some(edge.to) == graph.find(to))
            );
        }
    }
}
