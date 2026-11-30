# VitalSim

VitalSim is the starting point for a Rust application that will simulate live
patient vitals from emulated physiology and display them like a paramedic's
portable EKG monitor. Eventually, an LLM will interpret plain-language scenarios
and condition-change prompts into simulation parameters.

## Current status

This is a scaffold only. The UI and AI interpreter are empty modules. The
physiology library exposes a patient interface, anatomical respiratory and
cardiac conduction graphs, configured monitor outputs, and a one-millisecond
simulation clock, but no physiological equations
or intervention-response models yet. The executable prints a placeholder
message; it does not open a monitor, contact an LLM, or run the patient API.
No credentials or LLM provider configuration are required yet.

## Libraries

Dependencies are declared in [Cargo.toml](./Cargo.toml):

| Library | Intended role |
| --- | --- |
| `eframe` | Cross-platform egui monitor UI, with OpenGL rendering and Linux X11/Wayland support |
| `egui_plot` | Scrolling EKG and other vital-sign waveform plots |
| `tokio` | Async LLM requests, timers, and channels between application components |
| `reqwest` | JSON-over-HTTPS requests to a future LLM provider, using Rustls |
| `serde`, `serde_json` | Structured scenario parameters and JSON request/response handling |
| `ode_solvers` | Numerical integration of physiological differential equations |
| `petgraph` | Anatomical graph validation, reachability tests, and traversal ordering |
| `uom` | Unit-safe physical quantities using double-precision SI units |
| `rand`, `rand_distr` | Random events and Gaussian variability |
| `rand_chacha` | Seeded, independent random streams for reproducible scenarios |
| `thiserror` | Typed errors for simulation and interpreter failures |
| `tracing`, `tracing-subscriber` | Diagnostics and configurable logging |

These libraries are selected for future implementation, not used by the
placeholder executable yet. `eframe` exposes egui through `eframe::egui`;
`egui_plot` 0.38 uses the matching egui 0.37 release.

## Source layout

- [src/main.rs](./src/main.rs): placeholder executable.
- [src/lib.rs](./src/lib.rs): public module declarations.
- [src/ui/](./src/ui/): future portable-monitor display and controls.
- [src/interpreter/](./src/interpreter/): future scenario interpretation
  and validation before applying parameters to the simulator.
- [src/physiology/](./src/physiology/): importable `respiratory`, `cardiac`,
  `circulation`, and `patient` modules. These replace the individual-organ
  placeholders.
  [cardiac/](./src/physiology/cardiac/),
  [circulation/](./src/physiology/circulation/), and
  [respiratory/](./src/physiology/respiratory/) each use a `mod.rs` entry point
  so their implementations can grow into submodules without changing imports.

## Patient interface

`vitalsim::physiology::Patient` is the top-level object (PascalCase follows Rust
type conventions). System parameter types are importable from their respective
modules. `SimulationParameters`, `Intervention`, and `InputError` are also
re-exported from `physiology`.

The public outputs contain the **latest sample**, not growing histories:

| Field | Shape | Units / order |
| --- | --- | --- |
| `etco2` | `[f64; 1]` | mmHg |
| `spo2` | `[f64; 1]` | percent, 0-100 |
| `co` | `[f64; 1]` | cardiac output, liters/minute |
| `hr` | `[f64; 1]` | beats/minute |
| `bp` | `[f64; 2]` | mmHg: systolic, diastolic |
| `rr` | `[f64; 1]` | breaths/minute |
| `twelve_lead` | `TwelveLead` | Named ECG amplitudes in mV |

`cardiac::TwelveLead` replaces the indexed ECG array with named scalar fields:
`i`, `ii`, `iii` (standard limb leads), `avr`, `avl`, `avf` (augmented limb
leads), and `v1` through `v6` (precordial leads). For example, use
`patient.twelve_lead.ii` rather than an array index. `TwelveLead::default()` is
an all-zero signal, not a modeled normal ECG.

- `Patient::new(parameters)` validates the initial configuration.
- `sample()` advances `elapsed` by exactly one simulated millisecond, refreshes
  all outputs, and returns a borrowed patient snapshot. It does not sleep or
  guarantee wall-clock scheduling; callers retain samples if history is needed.
- `simulation_parameters(input)` atomically replaces all system parameters.
- `intervention(input)` atomically overrides only the selected systems.
  This is a parameter-patch placeholder, not a modeled drug or procedure.

Both input methods return `Result<(), InputError>`, preserve state on failure,
and affect outputs on the next sample without resetting time. Inputs must be
finite; scalar vitals and pressures must be nonnegative, SpO2 cannot exceed
100%, and systolic pressure cannot be below diastolic pressure. ECG amplitudes
may be negative. These are basic input checks, not clinical validation.

```rust
use vitalsim::physiology::{
    Intervention, Patient, SimulationParameters,
    cardiac::{CardiacParameters, TwelveLead},
    circulation::CirculationParameters,
    respiratory::RespiratoryParameters,
};

let respiratory = RespiratoryParameters { etco2: 35.0, spo2: 98.0, rr: 16.0 };
let mut patient = Patient::new(SimulationParameters {
    respiratory,
    cardiac: CardiacParameters { hr: 80.0, twelve_lead: TwelveLead::default() },
    circulation: CirculationParameters { co: 5.0, bp: [120.0, 80.0] },
})?;
patient.intervention(Intervention {
    respiratory: Some(RespiratoryParameters { spo2: 95.0, ..respiratory }),
    ..Intervention::default()
})?;
assert_eq!(patient.sample().spo2, [95.0]);
# Ok::<(), vitalsim::physiology::InputError>(())
```

## System interfaces

`cardiac::Cardiac`, `circulation::Circulation`, and `respiratory::Respiratory`
are independently importable, stateful interfaces. Each accepts its system's
parameter type and exposes:

- `new(input)`: validate initial parameters and start at time zero.
- `sample()`: advance simulated time by 1 ms and return borrowed system outputs.
  The output currently uses the parameter type because all signals are constant.
- `simulation_parameters(input)`: validate and replace that system's parameters.
- `intervention(input)`: a validated whole-system parameter override.
- `parameters()` and `elapsed()`: inspect configuration and simulated time.

Updates apply on the next sample; invalid inputs leave state unchanged.
`Patient` owns and samples these three interfaces together, keeping their clocks
synchronized and validating all systems before applying a patient-wide update.
Typed coupling now carries a frozen snapshot between modules; physiological
feedback equations and a real-time scheduler are not implemented yet.

```rust
use vitalsim::physiology::cardiac::{Cardiac, CardiacParameters, TwelveLead};

let mut cardiac = Cardiac::new(CardiacParameters {
    hr: 80.0,
    twelve_lead: TwelveLead { ii: 0.2, v1: -0.1, ..TwelveLead::default() },
})?;
cardiac.intervention(CardiacParameters {
    hr: 90.0,
    ..cardiac.parameters()
})?;
assert_eq!(cardiac.sample().twelve_lead.ii, 0.2);
assert_eq!(cardiac.elapsed().as_millis(), 1);
# Ok::<(), vitalsim::physiology::InputError>(())
```

## Cardiopulmonary coupling

[physiology/coupling.rs](./src/physiology/coupling.rs) defines
`CardiopulmonaryState`. Inspect the published snapshot through
`patient.coupling()`. Each system has an `interface` module defining concrete
input/output types, also re-exported from the system module:

| Interface | Receives | Publishes |
| --- | --- | --- |
| `CardiacInput` / `CardiacOutput` | Autonomic drive, ventricular loading, arterial blood gases, coronary flow | HR, optional ventricular activation and contractility, scaffold ECG |
| `CirculationInput` / `CirculationOutput` | HR/activation, contractility, intrathoracic pressure, arterial blood gases | CO/BP, pulmonary and coronary flow, optional stroke volume/loading and mixed venous gases |
| `RespiratoryInput` / `RespiratoryOutput` | Pulmonary perfusion, mixed venous gases, respiratory drive | Optional intrathoracic pressure and arterial gases, scaffold respiratory readings |

Each system exposes `advance(dt, &input) -> Result<SystemOutput, InputError>`,
`output()` (without stepping), and `last_input()`. `advance` validates before
mutation; zero duration is a no-op and clock overflow is rejected.
Legacy standalone `sample()` remains available for monitor-only sampling and
clears `last_input()` to avoid reporting an old coupled input for a new sample.

`Patient::sample()` coordinates one millisecond:

1. Copy the previous snapshot and construct every system's inputs from it.
2. Validate all inputs and clocks before advancing any module.
3. Advance all three systems; no module reads another module's new output.
4. Publish the next snapshot and update monitor fields from its outputs.

This gives an explicit one-step lag, independent of module execution order.
`try_sample()` exposes errors without panicking; the existing `sample()` is a
convenience wrapper that panics if the internal snapshot/time cannot be stepped.
Input updates remain atomic and become visible in outputs on the next tick,
then in downstream module inputs on the following tick. Graph node IDs remain
module-local. Circulation resolves its pulmonary and coronary boundary nodes
once at construction and publishes their current graph flows using named
left/right lung fields, rather than exporting those IDs.

Exchanged pressures, frequencies, volumes, flows, ratios, and molar
concentrations use `uom` double-precision types. `BloodGasState` distinguishes
O2/CO2 content, partial pressure, hemoglobin concentration, and saturation.
It is not inferred from SpO2 or ETCO2. No content mixing or hemoglobin-binding
equation is implemented yet. Intrathoracic and transmural filling pressures
may be negative; concentrations and flows cannot. Drive/saturation fractions
must be between zero and one.

**This implements the interface/coordinator stage, not a closed-loop
physiological model.** Existing `SimulationParameters` and interventions are
explicit scaffold monitor overrides. HR is passed to circulation, and
pulmonary perfusion is passed to respiration, but the receivers currently
retain those inputs without applying feedback equations. CO/BP still control
placeholder graph flow; they are not calculated from HR. Unknown activation,
contractility, preload/afterload, breathing pressure, blood gases, and autonomic
drive remain `None`, not made-up normal values.

The next model stage should introduce validated drivers (vascular/airway
resistance, contractility, respiratory drive), ventricular filling/pumping,
gas transport, and a time-dependent baroreflex. These should replace overrides
only in an explicit modeled mode, with numerical stability and conservation
tests before adding stochastic variability.

```rust
use uom::si::frequency::hertz;
use vitalsim::physiology::{
    Patient, SimulationParameters,
    cardiac::{CardiacParameters, TwelveLead},
    circulation::CirculationParameters,
    respiratory::RespiratoryParameters,
};

let mut patient = Patient::new(SimulationParameters {
    cardiac: CardiacParameters { hr: 80.0, twelve_lead: TwelveLead::default() },
    circulation: CirculationParameters { co: 5.0, bp: [120.0, 80.0] },
    respiratory: RespiratoryParameters { etco2: 35.0, spo2: 98.0, rr: 16.0 },
})?;
let previous = *patient.coupling();
patient.try_sample()?;
let input = patient.circulation().last_input().unwrap();
assert_eq!(input.heart_rate, previous.cardiac.heart_rate);
assert_eq!(input.heart_rate.get::<hertz>(), 80.0 / 60.0);
assert_eq!(patient.coupling().elapsed.as_millis(), 1);
# Ok::<(), vitalsim::physiology::InputError>(())
```

## Circulatory graph

`circulation::Circulation` is the single circulatory system object owned by
`Patient`. It owns an immutable anatomical topology and mutable per-node and
per-connection flow state. Access it through `patient.circulation().graph()`
or through a standalone `Circulation::graph()`.

[circulation/graph.rs](./src/physiology/circulation/graph.rs) defines:

- `CirculatoryGraph`: directed nodes and connections; `nodes()`,
  `connections()`, `find(name)`, and `node(id)` expose read-only inspection.
- `NodeId`: an identifier local to a graph.
- `BloodNode`: anatomical name, `NodeKind`, and flow in liters/minute.
- `BloodConnection`: source, destination, and flow in liters/minute.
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

Construction uses `petgraph` to validate/order a circuit with only the
left-atrium-to-left-ventricle return cut for computation; the exposed topology
retains the complete loop. Each `sample()` refreshes graph flow from configured
cardiac output, dividing outflow **equally among downstream connections** and
summing it at junctions. Flow is conserved, including portal and pulmonary
return, but these allocations are placeholders and **not physiological organ
perfusion estimates**. BP remains configured input. No resistance, compliance,
blood-volume storage, pressure gradients, oxygen transport, or pulsatility is
modeled yet; those will replace equal splitting using this graph as the basis.

```rust
use vitalsim::physiology::circulation::{Circulation, CirculationParameters};

let mut circulation = Circulation::new(CirculationParameters {
    co: 5.0, bp: [120.0, 80.0],
})?;
circulation.sample();
let graph = circulation.graph();
let liver = graph.find("liver").expect("liver is in the adult topology");
assert!(graph.node(liver).unwrap().flow_l_min > 0.0);
# Ok::<(), vitalsim::physiology::InputError>(())
```

## Respiratory graph

[respiratory/graph.rs](./src/physiology/respiratory/graph.rs) exposes
`RespiratoryGraph`, owned by `Respiratory`. Inspect it using
`patient.respiratory().graph()` or a standalone `Respiratory::graph()`.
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
not zero. Sampling does not fabricate ventilation from RR or oxygenation
from SpO2/ETCO2. These monitor values remain configured outputs.
Airway resistance, lung compliance, breathing mechanics, diffusion,
ventilation/perfusion matching, and hemoglobin binding remain future work.
Individual bronchopulmonary segments and alveoli are lumped; exchange in
respiratory bronchioles/ducts is represented by each lobe's alveolar unit.
See [OpenStax's respiratory overview](https://openstax.org/books/anatomy-and-physiology-2e/pages/22-chapter-review).

```rust
use vitalsim::physiology::respiratory::{
    LungLobe, NodeKind, Respiratory, RespiratoryParameters,
};

let respiratory = Respiratory::new(RespiratoryParameters {
    etco2: 35.0, spo2: 98.0, rr: 16.0,
})?;
let graph = respiratory.graph();
let alveoli = graph.find("right middle alveoli").unwrap();
assert_eq!(graph.node(alveoli).unwrap().kind, NodeKind::Alveoli(LungLobe::RightMiddle));
assert_eq!(graph.node(alveoli).unwrap().gas_pressures, None);
# Ok::<(), vitalsim::physiology::InputError>(())
```

## Cardiac conduction graph

[cardiac/graph.rs](./src/physiology/cardiac/graph.rs) exposes
`ConductionGraph`, owned by `Cardiac`. Access it using
`patient.cardiac().graph()` or `Cardiac::graph()`. Its inspection interface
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
All are initially unmodeled (`None`). Configured HR is not assumed to be an
SA-node intrinsic rate; HR and the named ECG leads remain configured outputs.

`petgraph` checks that the scaffold is acyclic. Tests verify SA reachability,
atrial-to-ventricular passage through the AV node, and ordering of every edge.
Future models must implement automaticity, conduction timing, refractoriness,
escape rhythms, ectopy, and ECG generation. Reentry, retrograde conduction,
autonomic innervation, and electromechanical coupling are not represented.
See [OpenStax's cardiac electrical activity overview](https://openstax.org/books/anatomy-and-physiology-2e/pages/19-2-cardiac-muscle-and-electrical-activity).

```rust
use vitalsim::physiology::cardiac::{
    Cardiac, CardiacParameters, NodeKind, TwelveLead,
};

let cardiac = Cardiac::new(CardiacParameters {
    hr: 80.0, twelve_lead: TwelveLead::default(),
})?;
let graph = cardiac.graph();
let sa = graph.find("sinoatrial node").unwrap();
assert_eq!(graph.node(sa).unwrap().kind, NodeKind::Pacemaker);
assert_eq!(graph.node(sa).unwrap().state.last_activation, None);
# Ok::<(), vitalsim::physiology::InputError>(())
```

## Stochastic foundation

[physiology::stochastic](./src/physiology/stochastic/) is a shared primitive
layer, separate from physiological waveform generation and sensor artifacts:

- `RandomSeed` creates caller-owned `RandomSource` streams for cardiac,
  circulation, respiratory, sensor artifacts, and scenario events. Sampling
  sensors does not consume physiological randomness.
- `GaussianParameters` and `Bounds` define independent bounded draws for
  per-event variability. Bounds **clip**, rather than statistically truncate,
  the distribution.
- `MeanRevertingParameters` controls a condition-driven mean, long-run
  standard deviation, correlation time, and bounds.
- `MeanRevertingNoise` implements `NoiseProcess::sample(dt, random)` using an
  exact unbounded Ornstein-Uhlenbeck transition followed by clipping.
- `RandomSource::event(rate_per_second, dt)` samples whether at least one
  Poisson event occurs in an interval, using `1 - exp(-rate * dt)`. It does
  not count multiple events.

Means, deviations, and bounds use the affected signal's units. Time is
explicitly supplied as `Duration`; a zero interval consumes no randomness.
Changing noise parameters validates atomically, preserves random stream
position, and constrains the current value to new bounds. Invalid inputs
return `InputError`. Seed, stream assignment, call order, time steps, and
dependency versions must be retained for replay; floating-point results are
not promised to be bit-identical across platforms.

```rust
use std::time::Duration;
use vitalsim::physiology::stochastic::{
    Bounds, MeanRevertingNoise, MeanRevertingParameters, NoiseProcess,
    RandomSeed, RandomStream,
};

let mut random = RandomSeed(42).stream(RandomStream::Respiratory);
let mut variability = MeanRevertingNoise::new(MeanRevertingParameters {
    mean: 0.0,
    standard_deviation: 0.5,
    correlation_time: Duration::from_secs(2),
    bounds: Bounds { min: -2.0, max: 2.0 },
}, 0.0)?;
let offset = variability.sample(Duration::from_millis(1), &mut random);
assert!((-2.0..=2.0).contains(&offset));
# Ok::<(), vitalsim::physiology::InputError>(())
```

These primitives are not yet connected to `Patient` or system outputs, so
existing samples remain constant. Future models will use physiological
state to configure variability, generate coherent waveforms (sharing cardiac
activity across ECG leads), and add sensor artifacts separately. No Perlin
noise dependency is needed for this initial statistical foundation.

## Development

Install Rust 1.95 or newer with Cargo (the GUI libraries require this minimum).
Native builds need a platform C/C++ toolchain and C standard-library development
headers (on Debian/Ubuntu, the `build-essential` and `libc6-dev` packages).
Reqwest's Rustls backend uses AWS-LC, which compiles native code. Errors about
missing `stdlib.h`, `sys/types.h`, or `bits/libc-header-start.h` indicate missing
or inaccessible development headers. Linux GUI execution will also need an
OpenGL-capable graphical environment.

```sh
cargo build
cargo run
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

Patient and standalone-system API tests cover sample shapes, millisecond
stepping, parameter updates, interventions, and invalid-input rejection,
including all twelve named ECG leads. A next step is to
implement coupled respiratory, cardiac, and circulatory dynamics, then connect
their signals to the UI before adding validated LLM scenario updates.

This project is intended for simulation and education, not clinical monitoring
or medical decision-making. No physiological accuracy has been validated.
