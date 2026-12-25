# Physiology engine completion plan

## Target and boundaries

The target is a reproducible adult cardiopulmonary training engine, with
coherent ECG, pressure, flow, ventilation, and gas responses to a declared set
of conditions and interventions. "Complete" means validated against that
declared scope, not every disease, organ, or arrhythmia. It does not mean
approved for clinical use.

Retain the public deterministic patient API, explicit units and initial
conditions, conserved compartment fluxes, atomic errors, and a single
simulation clock. Physiology must drive monitor signals; independently drawing
vital signs or adding noise to each ECG lead is not a physiological model.

## Implementation sequence

| Stage | Deliverables | Acceptance gate |
| --- | --- | --- |
| 0. Runnable statistical prototype (this change) | Opt-in seeded autonomic, stroke-volume, and breathing variability; respiratory-phase modulation of autonomic drive; a finite CSV simulation example | Same seed and inputs replay; acquisition cadence cannot change physiology or RNG history; failed operations roll back randomness; variability preserves blood volume, arrest, and prescribed apnea; disabling variability retains deterministic behavior |
| 1. Baselines and physical validity | Named, explicitly sourced baseline parameter sets; equilibrium initialization; units and admissible operating ranges; nitrogen/total alveolar gas and pressure accounting | Baseline pressure, output, gas content/pressure, and ECG measurements meet independently reviewed reference tolerances; total gas pressure stays physically consistent; long runs and extreme-state sweeps remain finite and conservative |
| 2. Cardiovascular mechanics | Lumped right/left atria and ventricles, systemic/pulmonary reservoirs, one-way valves, time-varying elastance, filling and ejection; distinguish stimulus, tissue capture, contraction, and perfusion | Preload, afterload, contractility, filling time, and AV timing affect output in the expected directions; premature/fast beats do not receive an unconditional full stroke; chamber/vascular volumes balance; tissue noncapture cannot silently cause ejection |
| 3. Respiratory mechanics and transport | Pressure-driven breathing with effort, compliance, resistance, inspiration/expiration, ventilator boundary conditions, regional V/Q and shunt; separate arterial, venous, and tissue gas stores with transit | Obstruction, reduced compliance, shunt, apnea, oxygen delivery, and positive pressure produce distinct, quantitatively tested trajectories; O2/CO2 balances include ventilation, transport, and metabolism; positive pressure couples to venous return |
| 4. Closed-loop regulation and metabolism | Filtered baroreflex affecting rate, contractility, and vascular tone; O2/CO2/pH-dependent respiratory drive; acid-base buffering, oxygen delivery/extraction, oxygen debt and lactate; explicit temperature assumptions | Hypoxia/hypercapnia alter endogenous drive, low delivery affects tissue metabolism and cardiac performance, and severe states progress without instructor overrides; feedback remains stable over the supported operating range |
| 5. Conditions and interventions | Stateful hemorrhage/fluids, pump failure, distributive/obstructive shock, airway/lung conditions, and ischemia; scoped drug PK/PD, pacing capture, CPR, defibrillation/cardioversion, and ventilation controls | Each supported scenario has an initial condition, untreated trajectory, treatment-response envelope, contraindication/limit handling, and regression tests; scenario commands modify causes rather than overwrite monitor numbers |
| 6. Measurement and application | Validated ECG morphology; anti-alias and acquisition filters; pressure transduction, pulse transport/plethysmography, pulse-oximeter and expired-gas/capnography models; freshness/quality flags; headless scenario runner, persistence/replay, then UI/interpreter integration | Sensor delay, low perfusion, contact loss, stale readings, and artifacts remain distinct from true physiology; spectral and reference-waveform tests pass; headless and UI runs replay the same scenario |

Stages build on the preceding physical models. Baseline/reference tests and
conservation checks accompany every stage rather than waiting until the end.
Small reduced-order models are preferred over a full ionic heart or exhaustive
anatomical solver unless a target scenario requires that detail.

The [student UI](../ui.md) already provides reduced-order intermittent NIBP,
estimated capnography, and bounded six-second twelve-lead capture. These make the
prototype usable but do not satisfy stage 6's sensor and diagnostic validation
gate; actual pneumatic cuff behavior, expired-gas transport, acquisition filtering,
and clinical reference calibration remain development work.

## Statistical pattern generation contract

- Use bounded, correlated mean-reverting processes for slow autonomic and
  respiratory variation, not independent white noise at every published sample.
- Use per-ejection Gaussian variability for stroke volume. This is a temporary
  reduced-order input until filling/contractility determine mechanical output.
- Tie respiratory sinus modulation to actual respiratory phase. Fixed-rate
  rhythm presets retain their configured autonomic sensitivity.
- Keep cardiac, circulation, respiratory, sensor-artifact, and scenario-event
  random streams separate. Seed and configuration are explicit; no wall-clock
  randomness. Commit random state only with a successful physiological step.
- Preserve absence: variability must not restart zero-rate breathing, produce
  ventilation with tidal volume equal to dead space, restore a zero stroke,
  or add mechanical beats to pulseless rhythms.
- Apply future pathological distributions to their mechanisms: validated
  interval/event models for ectopy and AF and condition-dependent variability.
  ECG sensor artifacts (broadband noise, baseline wander, motion bursts) are
  now modeled separately from physiology and calibrated against measured
  MIT-BIH/NST bands; keep them distinct from true physiological change.
- Retain seed, parameters, intervention timeline, solver cadence, and software
  version for replay. Floating-point replay across platforms is not guaranteed.

The current illustrative variability coefficients are not reference population
statistics. Clipped distributions do not retain their unbounded mean/variance
near limits, and respiratory/autonomic saturation can further change statistics.
Statistical realism requires fitting and out-of-sample validation, not just
checking that waveforms look irregular.

## Definition of the first complete training release

1. Publish a supported-condition/intervention matrix and quantitative reference
   envelopes, reviewed by physiology/domain experts.
2. Pass baseline, transition, conservation, numerical-refinement, extreme-state,
   long-duration, seeded-replay, and multi-seed statistical tests for that matrix.
3. Validate ECG intervals/morphology and instrument bandwidth, delays, artifacts,
   and missing/stale-data behavior independently of physiological state.
4. Demonstrate headless end-to-end scenarios and equivalent UI playback without
   changing solver or random-stream history.
5. Document unsupported conditions, approximation errors, parameter provenance,
   and the explicit prohibition on clinical decision-making.

The statistical integration and demo satisfy stage 0 only. They do not repair
the current fixed-stroke mechanics, systemic-to-pulmonary-flow approximation,
well-mixed blood reservoir, or missing gas-to-cardiac/respiratory feedback.
