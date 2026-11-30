# VitalSim

VitalSim is the starting point for a Rust application that will simulate live
patient vitals from emulated physiology and display them like a paramedic's
portable EKG monitor. Eventually, an LLM will interpret plain-language scenarios
and condition-change prompts into simulation parameters.

## Current status

The UI and AI interpreter are empty modules. The physiology library exposes
an experimental coupled patient model, anatomical graph scaffolds, and a
one-millisecond simulation clock. The executable prints a placeholder
message; it does not open a monitor, contact an LLM, or run the patient API.
No credentials or LLM provider configuration are required yet. None of the
physiological models or rhythm presets are clinically validated.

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

`vitalsim::physiology::Patient` takes physiological parameters, explicit
initial conditions, and external controls. This **replaces** the old patient
monitor-override API; `SimulationParameters`, `Intervention`, and direct
monitor fields are no longer patient inputs or outputs. The independent
standalone scaffold interfaces described below remain available.

- `Patient::new(parameters: PatientParameters, controls: PatientControls)`
  validates the models and requires identical total blood volume in circulation
  and respiratory gas parameters.
- `try_sample()` atomically advances all models by exactly 1 ms and returns a
  `PatientOutput`; `sample()` is the convenience wrapper that panics on failure.
  Neither sleeps nor schedules wall-clock time.
- `set_controls()` changes autonomic baseline, optional baroreflex, respiration
  and metabolism. `set_rhythm()` applies a named pacing preset;
  `set_pacing_parameters()` accepts edited/custom pacing parameters.
  `set_hemodynamic_parameters()` changes vascular properties and stroke volume
  without changing stored blood volumes. Invalid changes leave state unchanged.
- `output()` gives the latest snapshot. Its `cardiac`, `circulation`, and
  `respiratory` fields contain events, pressure and flow, and gases. These are
  model outputs, not ECG, ETCO2, or pulse-oximeter sensor waveforms.

Parameters use explicit suffixes for units; rates, volumes, pressures and
concentrations are finite and nonnegative, compliances/resistances are positive,
and fractions are in 0..=1. See the executable setup in
[tests/cardiopulmonary_model.rs](./tests/cardiopulmonary_model.rs).

```rust
use vitalsim::physiology::{
    Patient, PatientParameters, PatientControls, RespiratoryControls,
    cardiac::{CardiacControls, Rhythm},
    circulation::{HemodynamicParameters, HemodynamicState},
    respiratory::{GasModelParameters, GasModelState},
};

// Illustrative values only; not a calibrated or clinically validated patient.
let parameters = PatientParameters {
    cardiac: Rhythm::NormalSinus.parameters(),
    circulation: HemodynamicParameters {
        arterial_compliance_l_mmhg: 0.015, venous_compliance_l_mmhg: 0.2,
        arterial_unstressed_volume_l: 0.3, venous_unstressed_volume_l: 2.4,
        systemic_resistance_mmhg_min_l: 18.0, stroke_volume_l: 0.07,
    },
    circulation_initial: HemodynamicState { arterial_volume_l: 1.8, venous_volume_l: 3.2 },
    respiratory: GasModelParameters {
        alveolar_volume_l: 3.0, blood_volume_l: 5.0, dry_gas_pressure_mmhg: 713.0,
        hemoglobin_mmol_l: 2.3, oxygen_p50_mmhg: 26.8, oxygen_hill_coefficient: 2.7,
        co2_capacity_mmol_l_mmhg: 0.5, exchange_efficiency: 0.9,
    },
    respiratory_initial: GasModelState {
        alveolar_o2_mmhg: 100.0, alveolar_co2_mmhg: 40.0,
        blood_o2_mmol_l: 7.0, blood_co2_mmol_l: 23.0,
    },
};
let controls = PatientControls {
    autonomic: CardiacControls { sympathetic: 0.3, parasympathetic: 0.3 },
    baroreflex: None,
    respiratory: RespiratoryControls {
        frequency_bpm: 12.0, tidal_volume_l: 0.5, dead_space_l: 0.15,
        inspired_o2_fraction: 0.21, inspired_co2_fraction: 0.0,
        oxygen_consumption_mmol_min: 10.0, co2_production_mmol_min: 8.0,
    },
};
let mut patient = Patient::new(parameters, controls)?;
patient.set_rhythm(Rhythm::CompleteAvBlock)?;
let sample = patient.try_sample()?;
assert_eq!(sample.elapsed.as_millis(), 1);
# Ok::<(), vitalsim::physiology::InputError>(())
```

### Rhythm presets

`Rhythm::parameters()` returns editable starting parameters, and
`patient.set_rhythm(Rhythm::...)` selects one without an AI-generated parameter
set. `Rhythm::ALL` lists supported values and `name()` gives the instructor
label. A label can be parsed with `"Normal sinus rhythm".parse::<Rhythm>()`;
parsing is case-insensitive, accepts spaces, hyphens or underscores, and
returns an error for unsupported rhythms rather than guessing. With equal
sympathetic and parasympathetic controls, the initial values are:

| Preset | SA rate bpm | AV escape bpm | AV conduction |
| --- | ---: | ---: | --- |
| `NormalSinus` | 75 | 45 | enabled |
| `SinusBradycardia` | 45 | 45 | enabled |
| `SinusTachycardia` | 130 | 45 | enabled |
| `JunctionalEscape` | 0 | 45 | enabled |
| `CompleteAvBlock` | 75 | 45 | disabled |
| `Asystole` | 0 | 0 | disabled |

Presets use an AV delay of 150 ms, refractory period of 300 ms, and autonomic
gains of 0.5. Autonomic feedback can change the effective SA rate. Applying a
preset resets pacemaker timing and pending conduction, but not elapsed time,
circulation, blood gases, or the previous measured ventricular interval.
The model does not generate ECG morphology, identify arrhythmias, or represent
atrial fibrillation, ventricular tachycardia/fibrillation, ectopy, or reentry.
The named presets are simple deterministic educational starting points, not
validated representations or clinical diagnostic criteria.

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

Updates apply on the next sample; invalid inputs leave state unchanged. These
are legacy monitor-output scaffolds and are **not** the systems used by the
modeled `Patient`.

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

## Experimental breathing and blood gases

`respiratory::RespiratoryModel` can be used independently and is also used by
`Patient`. It does not drive the legacy `Respiratory` scaffold or anatomical
graph. The interpreter is not implemented; callers must supply physiological
estimates and initial state explicitly. No parameter set or output is
clinically validated.

- `GasModelParameters` defines fixed alveolar and blood volumes, dry gas
  pressure, hemoglobin concentration, O2 dissociation curve, a linear CO2
  content coefficient, and pulmonary exchange efficiency.
- `GasModelState` specifies initial alveolar O2/CO2 partial pressures and
  blood O2/CO2 contents. These are starting conditions, not monitor overrides.
- `BreathingControls` specifies respiratory frequency, tidal and dead-space
  volumes, inspired O2/CO2 fractions, pulmonary flow, O2 consumption, and CO2
  production. Controls are validated on each `advance` and can change between
  steps; `advance` does not mutate state on an error.
- Output includes alveolar pressures, mixed-venous blood gases, and arterial
  blood gases when pulmonary flow is nonzero. The arterial saturation is a
  model-derived estimate, not a pulse-oximeter sensor simulation. Breath rate
  is the rate from the last two completed breaths; it is unavailable before
  two completions and remains the last measured value during apnea.

The model has one well-mixed alveolar compartment and one systemic blood
reservoir. Alveolar ventilation is `(tidal volume - dead space) * frequency`;
gas in that compartment approaches inspired concentrations exponentially.
Blood passes the lung according to the supplied pulmonary flow; exchange
approaches alveolar equilibrium with the configured efficiency and is limited
by the gas available in each compartment. Gas removed from one compartment is
added to the other. Tissue metabolism removes O2 from the blood reservoir and
adds CO2. If available O2 is insufficient for the requested consumption, CO2
production is reduced by the same fraction; when requested O2 consumption is
zero, configured CO2 production is independent. A Hill curve and dissolved-O2
term convert between oxygen content and saturation/pressure; CO2 content
is approximated as a linear function of partial pressure. Gas amounts use an
ideal-gas approximation at 37 C.

This is deliberately not a detailed lung, blood, or tissue model: ventilation
is averaged rather than a breath waveform; transit delay, pH, temperature
variation, hemoglobin chemistry, pressure regulation, and nitrogen balance
are not modeled. In extreme states the modeled O2 and CO2 partial pressures
can sum to more than dry gas pressure. ETCO2 is not produced, because expired
gas and a sensor are not modeled. The blood reservoir includes all blood and
is not a separate arterial and venous transport network. Results depend on
step size; the tests check refinement for one representative configuration,
not numerical accuracy for every input. Small steps and independent validation
are required before interpreting results.

```rust
use std::time::Duration;
use vitalsim::physiology::respiratory::{
    BreathingControls, GasModelParameters, GasModelState, RespiratoryModel,
};

// Illustrative values only, not a calibrated or clinically validated patient.
let mut model = RespiratoryModel::new(
    GasModelParameters {
        alveolar_volume_l: 3.0, blood_volume_l: 5.0,
        dry_gas_pressure_mmhg: 713.0, hemoglobin_mmol_l: 2.3,
        oxygen_p50_mmhg: 26.8, oxygen_hill_coefficient: 2.7,
        co2_capacity_mmol_l_mmhg: 0.5, exchange_efficiency: 0.9,
    },
    GasModelState {
        alveolar_o2_mmhg: 100.0, alveolar_co2_mmhg: 40.0,
        blood_o2_mmol_l: 7.0, blood_co2_mmol_l: 23.0,
    },
)?;
let controls = BreathingControls {
    frequency_bpm: 12.0, tidal_volume_l: 0.5, dead_space_l: 0.15,
    inspired_o2_fraction: 0.21, inspired_co2_fraction: 0.0,
    pulmonary_flow_l_min: 5.0, oxygen_consumption_mmol_min: 10.0,
    co2_production_mmol_min: 8.0,
};
let output = model.advance(Duration::from_millis(1), &controls)?;
assert!(output.arterial_blood_gas.is_some());
# Ok::<(), vitalsim::physiology::InputError>(())
```

## Cardiopulmonary coupling

The modeled patient advances in this order on every 1 ms step:

1. The optional baroreflex reads the previous arterial pressure and relaxes
   autonomic drive toward pressure-dependent targets.
2. The SA/AV model advances, using that drive. Each ventricular activation
   triggers ejection from the venous into the arterial reservoir.
3. Pressure-driven systemic flow transfers blood back to the venous reservoir,
   conserving total circulating volume. The current average systemic outflow
   supplies the respiratory model's pulmonary flow.
4. The respiratory model updates its single well-mixed blood-gas reservoir
   and alveolar gases. All changes are committed together only on success.

Pressure is the nonnegative stressed volume divided by compliance. Systemic
outflow is proportional to the positive arterial-venous pressure gradient and
limited to prevent reversal or negative volumes in a step. Each ejection is
the configured stroke volume, capped by available venous blood. Cardiac
output is estimated from ejected volume with a five-second exponential time
constant; it is unavailable before the first beat and decays during arrest.
Instantaneous flow is **not** a beat-averaged cardiac-output measurement. Systolic and
diastolic pressures are extrema of the previous completed beat interval and
are unavailable until the second beat. Like last-interval heart rate, they can
be stale during arrest.

This is a minimal, reduced-order loop: the pulmonary flow approximation is
systemic outflow, not a separate right-heart/pulmonary circuit; stroke volume
does not respond to loading or contractility; and the blood-gas reservoir is
well mixed rather than separate arterial and venous volumes. Blood gases do not
feed back into cardiac function or respiratory drive. The optional baroreflex
only controls SA rate, not vascular resistance or contractility. There is no
ECG or sensor model, and the anatomical graphs are not driven by this model.
Results are not clinically validated.

## Circulatory graph

The legacy standalone `circulation::Circulation` owns an immutable anatomical
topology and mutable per-node and per-connection flow state, accessible through
`Circulation::graph()`. It is separate from the modeled `Patient` circulation.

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
`RespiratoryGraph`, owned by the legacy standalone `Respiratory`. Inspect it
using `Respiratory::graph()`; the modeled patient does not update this graph.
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
`ConductionGraph`, owned by the legacy standalone `Cardiac`. Access it using
`Cardiac::graph()`; the modeled patient does not update this graph. Its inspection interface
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
The separate patient pacing model implements simplified automaticity,
conduction timing, refractoriness, and escape rhythms without using this graph.
Ectopy, ECG generation, reentry, and retrograde conduction are not represented.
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

These primitives are not yet connected to `Patient` or system outputs.
Future models may use physiological
state to configure variability, generate coherent waveforms (sharing cardiac
activity across ECG leads), and add sensor artifacts separately. No Perlin
noise dependency is needed for this initial statistical foundation.

## Logging

[src/logging.rs](./src/logging.rs) configures the existing `tracing` and
`tracing-subscriber` dependencies. The executable calls `logging::init()` once
at startup. Library users may call it themselves or install their own tracing
subscriber; constructing a patient never installs a global subscriber.
`logging::subscriber(filter, writer)` builds the same formatter for a custom
sink or scoped dispatcher without installing it globally.

Logs go to **stderr**, leaving stdout available for application data. Each
line includes a timestamp, severity, full Rust module target (such as
`vitalsim::physiology::respiratory`), active operation spans, and structured
fields. ANSI coloring is disabled for readable redirected logs.

| Level | Convention |
| --- | --- |
| `ERROR` | Unrecoverable application failures (returned startup errors also appear on stderr) |
| `WARN` | Rejected inputs or failed operations; the error is still returned |
| `INFO` | Patient/system initialization and accepted parameter updates |
| `DEBUG` | Graph sizes, random stream/noise setup, and intervention requests |
| `TRACE` | Per-step system refreshes and published coupling snapshots |

Default filtering is `warn,vitalsim=info`: normal operation does not log every
millisecond or dump patient parameters. Operation spans correlate nested
patient/system calls. Sampling fields explicitly label simulated elapsed
milliseconds and step microseconds; the line timestamp is wall-clock time.
Invalid inputs are logged at public operation boundaries, not repeatedly in
low-level validators. Intervention failures are logged by the parameter update
they invoke, retaining intervention context.

```sh
cargo run
RUST_LOG=debug cargo run
RUST_LOG='warn,vitalsim::physiology::respiratory=trace' cargo run
RUST_LOG='warn,vitalsim::physiology::patient=trace' cargo run
cargo run 2>vitalsim.log
```

The current executable only emits startup messages; per-system logs appear
when the library's simulation APIs are exercised. `RUST_LOG=off` disables logs.
Malformed or non-Unicode `RUST_LOG` values and duplicate global subscriber
initialization return errors rather than silently falling back. Filtering is
configured at startup; runtime reload, log rotation, and file persistence are
not implemented.

For new modules, use `tracing::info!`, `debug!`, etc. without overriding
`target`; tracing automatically uses the calling Rust module. Use named fields
and `#[tracing::instrument(skip_all, ...)]` operation spans rather than dumping
input structs, credentials, scenario text, or complete patient state. Keep hot
sampling events at `TRACE`. New async work should carry tracing spans into
spawned tasks so operation context remains available.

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

Tests cover rhythm event sources, circulation and gas conservation, arrest,
pressure feedback, input rejection, and the standalone scaffold APIs. Next
steps include physiological validation and richer heart/lung models before
connecting signals to the UI and adding validated LLM scenario updates.

This project is intended for simulation and education, not clinical monitoring
or medical decision-making. No physiological accuracy has been validated.
