# Circulatory graph

`CirculatoryGraph::adult()` constructs an immutable anatomical topology.
It is separate from the modeled `Patient` circulation and does not model flow.

[circulation/graph.rs](../../../src/physiology/circulation/graph.rs) defines:

- `CirculatoryGraph`: directed nodes and connections; `nodes()`,
  `connections()`, `find(name)`, and `node(id)` expose read-only inspection.
- `NodeId`: an identifier local to a graph.
- `BloodNode`: anatomical name and `NodeKind`.
- `BloodConnection`: source and destination.
- `NodeKind`: artery, vein, organ vascular bed, or heart chamber.

The adult scaffold includes the four heart chambers, aorta and venae cavae;
bilateral pulmonary arteries and four pulmonary veins; coronary arteries
(including LAD and circumflex) and coronary sinus; carotid, vertebral, jugular,
subclavian, and upper-limb vessels; thoracic/bronchial and azygos pathways;
celiac, mesenteric, hepatic portal, renal, adrenal, and gonadal pathways; and
iliac, femoral, tibial, fibular, and saphenous lower-limb vessels. Organs and
regional vascular beds connect arterial supply to venous drainage. Intestinal
and splenic return passes through the portal vein and liver before the IVC.

This is a **major-vessel model, not an exhaustive anatomical atlas**.
Small branches and capillary networks are lumped into vascular beds; anatomical
variants, collateral routes, and detailed organ supply are omitted. Coronary
branching assumes right dominance. Bronchial return is simplified to the azygos
system, omitting its pulmonary-venous shunt. Paired structures are separate nodes.
The main pathways follow
[OpenStax's circulatory pathways overview](https://openstax.org/books/anatomy-and-physiology-2e/pages/20-5-circulatory-pathways).

The graph retains the complete circulatory loop. It has no flow or pressure
state and is not synchronized with the patient model.

```rust
use vitalsim::physiology::circulation::CirculatoryGraph;

let graph = CirculatoryGraph::adult();
let liver = graph.find("liver").expect("liver is in the adult topology");
assert_eq!(graph.node(liver).unwrap().name, "liver");
```
