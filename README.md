# VitalSim

VitalSim is an early-stage Rust project for simulating patient physiology for
training. It currently provides an experimental coupled cardiac, circulation,
and respiratory library with an initial twelve-lead ECG forward model,
opt-in seeded physiological variability, a student-facing portable ECG monitor,
and a runnable headless CSV example. The scenario interpreter is not implemented.

**The models and rhythm presets are not clinically validated. Do not use
VitalSim for clinical monitoring or medical decision-making.**

## Getting started

Install Rust 1.95 or newer and a native C/C++ toolchain, then:

```sh
cargo build
cargo test
cargo run
cargo run -- --check
cargo run --example simulate -- 10 42 > simulation.csv
```

`cargo run` opens the [student monitor](docs/ui.md) with a preconditioned resting
adult in normal sinus rhythm. It displays stationary-sweep ECG, intermittent
NIBP cuff readings (automatic every five simulated minutes), calculated oxygen
saturation, and estimated square-wave capnography with respiratory rate.
A separate pink-grid window captures six seconds of all twelve ECG leads.
Pause/resume, reset, lead selection, sweep speed, and gain are available. Startup preconditions
30 simulated seconds and can take several seconds in debug builds.
The live demo includes reproducible, pronounced respiratory sinus variation
(approximately 25 bpm peak-to-peak, seed 42), variable breathing rate/depth,
and breath-resolved CO2 pressure changes. Reset replays the same trajectory.
This is a teaching profile, not a population-normal variability claim;
the generic variability defaults remain gentle.
`cargo run -- --check` initializes the same physiological scenario without
requiring a display.

The example runs ten simulated seconds with seed 42, without wall-clock
pacing, and writes raw 1,000 Hz ECG and physiological snapshots to CSV.
Arguments are optional positive whole seconds and an unsigned seed, defaulting
to 10 and 42. Missing measurements are blank, not zero. Logs and the
unvalidated-model warning go to stderr. Identical seeds and inputs replay the
same CSV on the same build/platform. The illustrative setup is not a calibrated
reference patient, and no UI is opened.

The native monitor needs an OpenGL-capable X11/Wayland or other supported desktop.
See the [development guide](docs/lib.md) for native dependencies and additional checks.

## Documentation

Documentation follows the source module layout:

- [Patient API and coupling](docs/physiology/patient.md)
- [Student monitor, controls, and memory limits](docs/ui.md)
- [Engine completion plan and acceptance gates](docs/physiology/roadmap.md)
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

The anatomical graphs are not yet connected to the patient model. Statistical
primitives now drive optional patient input variation, not sensor artifacts or
clinically fitted rhythm distributions. The interpreter remains a placeholder.
