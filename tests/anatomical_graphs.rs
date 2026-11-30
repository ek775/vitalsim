use vitalsim::physiology::{
    cardiac::ConductionGraph, circulation::CirculatoryGraph, respiratory::RespiratoryGraph,
};

#[test]
fn anatomical_scaffolds_remain_publicly_constructible() {
    let cardiac = ConductionGraph::adult();
    assert!(cardiac.find("sinoatrial node").is_some());
    assert!(cardiac.find("atrioventricular node").is_some());
    let circulation = CirculatoryGraph::adult();
    assert!(circulation.find("left ventricle").is_some());
    assert!(circulation.find("hepatic portal vein").is_some());
    let respiratory = RespiratoryGraph::adult();
    assert!(respiratory.find("right middle alveoli").is_some());
}
