# VitalSim

VitalSim is an early-stage Rust project for simulating patient physiology for
training. It currently provides an experimental coupled cardiac, circulation,
and respiratory library with an initial twelve-lead ECG forward model;
a monitor UI and scenario interpreter are planned
but not implemented.

**The models and rhythm presets are not clinically validated. Do not use
VitalSim for clinical monitoring or medical decision-making.**

## Getting started

Install Rust 1.95 or newer and a native C/C++ toolchain, then:

```sh
cargo build
cargo test
cargo run
```

The executable currently emits a startup message on stderr; it does not start
a simulation or open a UI. See the [development guide](docs/lib.md) for native
dependencies and additional checks.

## Documentation

Documentation follows the source module layout:

- [Patient API and coupling](docs/physiology/patient.md)
- [Acquisition rates and requested ECG bandwidths](docs/physiology/patient.md#acquisition-rate-and-ecg-bandwidth)
- [Cardiac pacing and 61 rhythm/conduction presets](docs/physiology/cardiac/model.md)
- [Cardiac electrical sources, electrodes, and twelve-lead ECG](docs/physiology/cardiac/waveform.md)
- [Circulation model](docs/physiology/circulation/model.md)
- [Breathing and blood gases](docs/physiology/respiratory/model.md)
- Anatomical scaffolds: [cardiac](docs/physiology/cardiac/graph.md),
  [circulation](docs/physiology/circulation/graph.md), and
  [respiratory](docs/physiology/respiratory/graph.md)
- [Blood-gas quantities](docs/physiology/coupling.md) and
  [stochastic primitives](docs/physiology/stochastic/mod.md)
- [Logging](docs/logging.md) and [development](docs/lib.md)

The anatomical graphs and stochastic primitives are not yet connected to the
patient model. The interpreter and UI modules remain placeholders.
