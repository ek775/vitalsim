# Respiratory graph

[respiratory/graph.rs](../../../src/physiology/respiratory/graph.rs) exposes
`RespiratoryGraph`, constructed with `RespiratoryGraph::adult()`; the modeled
patient does not update this graph.
Like the circulation graph, it provides `nodes()`, `connections()`,
`find(name)`, and `node(id)` with graph-local `NodeId` values.

The airway tree connects the environment through nasal and oral routes,
pharynx, larynx, trachea, carina, main bronchi, and the five lung lobes.
Each lobe has lumped segmental bronchi, conducting/terminal bronchioles,
respiratory bronchioles, alveolar ducts, and an alveolar compartment.
The right middle/lower routes branch through the bronchus intermedius.

`RespiratoryNode` contains a typed `NodeKind` and optional `GasPressures`
(oxygen and carbon dioxide partial pressures in mmHg). `LungSide` and
`LungLobe` identify regional compartments. `RespiratoryConnection::transport`
distinguishes:

- `Airflow`: liters/second; the edge points toward alveoli, with negative
  flow reserved for expiration over the same connection.
- `Perfusion`: liters/minute; arterial blood enters each lobe's pulmonary
  capillary compartment and returns to its side's venous compartment.
- `GasExchange`: mmol/second; oxygen edges point from alveoli to blood,
  and carbon dioxide edges point from blood to alveoli.

Air and blood are distinct compartments, connected by gas diffusion rather
than direct airflow. Every alveolar compartment has both gas-exchange edges.
The pulmonary blood compartments are future coupling boundaries for the
circulatory graph's left/right lung beds; **blood flow and gas state are not
yet synchronized between graphs**.

All gas pressures and transport rates start as `None`, meaning unmodeled,
not zero. The separate respiratory model implements simplified whole-lung gas
exchange and hemoglobin binding, but does not update this graph. Airway
resistance, lung compliance, and regional ventilation/perfusion matching remain
future work.
Individual bronchopulmonary segments and alveoli are lumped; exchange in
respiratory bronchioles/ducts is represented by each lobe's alveolar unit.
See [OpenStax's respiratory overview](https://openstax.org/books/anatomy-and-physiology-2e/pages/22-chapter-review).

```rust
use vitalsim::physiology::respiratory::{
    LungLobe, NodeKind, RespiratoryGraph,
};

let graph = RespiratoryGraph::adult();
let alveoli = graph.find("right middle alveoli").unwrap();
assert_eq!(graph.node(alveoli).unwrap().kind, NodeKind::Alveoli(LungLobe::RightMiddle));
assert_eq!(graph.node(alveoli).unwrap().gas_pressures, None);
```
