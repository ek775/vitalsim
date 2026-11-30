# Cardiac conduction graph

[cardiac/graph.rs](../../../src/physiology/cardiac/graph.rs) exposes
`ConductionGraph`, constructed using `ConductionGraph::adult()`; the modeled
patient does not update this graph. Its inspection interface
matches the other graphs, with an additional `conduction_order()` giving
a topological traversal order, **not activation timestamps**.

The heart's autorhythmic cells are specialized **cardiomyocytes, not neurons**.
The normal antegrade graph includes the SA node, right/left atrial myocardium,
Bachmann bundle, AV node, His bundle, right/left bundle branches, left
anterior/posterior/septal fascicles, bilateral Purkinje networks, and ventricular
and septal myocardium. Atrial propagation is lumped rather than represented as
discrete insulated internodal tracts. Septal fascicular anatomy varies; this
is a simplified representative topology.

`ConductionNode` distinguishes pacemaker, conduction tissue, and working
myocardium, with optional intrinsic rate and `ElectricalState` fields for
membrane potential (mV), last activation, and refractory-until time.
`ConductionConnection` exposes an optional propagation delay.
All are initially unmodeled (`None`).

`petgraph` checks that the scaffold is acyclic. Tests verify SA reachability,
atrial-to-ventricular passage through the AV node, and ordering of every edge.
The separate patient pacing model implements simplified automaticity,
conduction timing, refractoriness, and escape rhythms without using this graph.
The [ECG forward model](waveform.md) uses spatial myocardial strands driven by
pacing events, not this graph. Ectopy and timed retrograde activation are
implemented in the rhythm driver; this graph still has no ectopic/reentrant
or retrograde propagation.
See [OpenStax's cardiac electrical activity overview](https://openstax.org/books/anatomy-and-physiology-2e/pages/19-2-cardiac-muscle-and-electrical-activity).

```rust
use vitalsim::physiology::cardiac::{ConductionGraph, NodeKind};

let graph = ConductionGraph::adult();
let sa = graph.find("sinoatrial node").unwrap();
assert_eq!(graph.node(sa).unwrap().kind, NodeKind::Pacemaker);
assert_eq!(graph.node(sa).unwrap().state.last_activation, None);
```
