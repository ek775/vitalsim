# VitalSim

VitalSim is an early-stage Rust project for simulating patient physiology for
training. It currently provides an experimental coupled cardiac, circulation,
and respiratory library with an initial twelve-lead ECG forward model,
opt-in seeded physiological variability, a student-facing portable ECG monitor,
and an Ollama-backed training-scenario interpreter.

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

## Scenario agent

```sh
cargo run -- --scenario "Sinus tachycardia with breathing at 24 breaths/min"
cargo run --example agent -- "Atrial fibrillation, breathing at 18 breaths/min"
```

The backend currently uses the hardcoded Ollama server
`https://cachyos-x8664-1.tailb546ea.ts.net/ollama` and `gpt-oss:20b`.
Your machine needs access to that server through the tailnet. Scenario prompts
and the current patient configuration are sent to it. The native UI waits for generation
before opening; the headless `agent` example prints validated scenario JSON and
checks one simulated second without opening a window.

The agent receives a generated schema for all patient configuration groups:

| Group | Controls |
| --- | --- |
| `rhythm`, `pacing` | All 61 presets, SA/escape rates, AV conduction/delay/refractory timing, autonomic gains |
| `autonomic`, `baroreflex` | Sympathetic/parasympathetic drive; enable/disable feedback, pressure target, gain, time constant |
| `respiratory` | Rate, tidal/dead-space volumes, inspired O2/CO2 fractions, O2 consumption and CO2 production |
| `hemodynamics` | Arterial/venous compliance and unstressed volumes, systemic resistance, stroke volume |
| `gas_exchange` | Alveolar/blood volumes, dry-gas pressure, hemoglobin, O2 affinity/Hill coefficient, CO2 capacity, exchange efficiency |
| `initial_circulation`, `initial_gases` | Conserved compartment volumes, initial alveolar pressures and blood gas stores |
| `ecg` | Torso conductivity/electrode positions; complete myocardial geometry, conduction, AP amplitude/duration/recovery and regional resting/AP voltage gradients |
| `variability` | Enable/disable, seed, bounded distributions and correlation times, respiratory sinus modulation |
| `breath_resolved_ventilation` | Inspiratory wash-in versus cycle-averaged ventilation |

Omitted/null controls preserve existing inputs, but agent responses must select
at least one concrete parameter. Empty/all-null responses and empty nested
updates are rejected. Every agent response must enable bounded physiological
variability with an explicit reproducible seed and at least one active noise
process or respiratory sinus modulation. Missing, disabled, or all-constant
profiles are rejected. Normal patients also receive plausible individual
baseline differences informed by supplied demographics; missing demographics
are not invented. These are illustrative
teaching assumptions, not a calibrated demographic model.
Most groups accept partial field updates, so the model need not repeat
unchanged values. Enabling baroreflex or variability uses complete parameter
objects supplied in the schema/current configuration. `ecg.strand_updates`
can edit individual indexed strands without repeating their unchanged fields
or the entire geometry. The original top-level
`respiratory_rate_bpm`, `tidal_volume_l`, and `inspired_o2_fraction` aliases
remain supported; conflicting aliases/groups are errors.

Structured output is validated against the patient API and applied atomically
before monitor preconditioning. Gas properties, initial conditions, and
myocardial changes require simulation time zero; existing live setters preserve
time and state for pacing, controls, hemodynamics, and electrode geometry.
Blood and circulation volumes must remain consistent. Invalid parameters,
network failures, and incomplete model output are explicit errors.

Regional voltage gradients create **illustrative ST-like changes through the
ECG source projection**, not arbitrary per-lead offsets. This is not a
validated ischemia/infarction or coronary-perfusion model, nor does it provide
calibrated lead-level ST amplitudes. Symptoms alone do not mandate an abnormal
ECG. Measured vitals still emerge from physiology, not direct display settings.

There are no drug tools, timed events, chat UI, or autonomous ongoing patient
control yet. Generated scenarios start from the normal-sinus baseline with the
agent-selected seeded variability enabled. Monitor reset replays the generated
baseline and random state.

## Headless simulation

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
primitives now drive optional patient input variation and optional ECG sensor
artifacts (broadband noise, baseline wander, motion bursts), not clinically
fitted rhythm distributions. Generated scenarios are not clinically validated.
