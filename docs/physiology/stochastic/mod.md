# Stochastic foundation

[physiology::stochastic](../../../src/physiology/stochastic/) is a shared primitive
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

## Patient pattern integration

`physiology::variability::PatientVariabilityParameters` connects these primitives
to the existing patient engine. Variation is **off by default**:

```rust
use vitalsim::physiology::{
    stochastic::RandomSeed,
    variability::PatientVariabilityParameters,
};

// With an existing Patient:
// patient.set_variability(RandomSeed(42), PatientVariabilityParameters::default())?;
// let output = patient.try_sample()?;
// let modulation = patient.variability();
// patient.disable_variability();
```

The finite [simulation example](../../../examples/simulate.rs) demonstrates the
complete setup: `cargo run --example simulate -- 10 42 > simulation.csv`.
It and the live monitor use the named `pronounced_respiratory()` profile,
with approximately 25 bpm peak-to-peak respiratory sinus variation, stronger
correlated breathing-rate/depth changes, and opt-in breath-resolved ventilation.
`PatientVariabilityParameters::default()` stays gentle, and patient variability
remains disabled until configured. The named profile is an illustrative,
pronounced-RSA phenotype, not an asserted normal distribution for all adults.
See the [monitor profile and references](../../ui.md) for parameters and limits.

| Pattern | Application | Stream |
| --- | --- | --- |
| Bounded mean-reverting autonomic balance | Added to sympathetic and subtracted from parasympathetic baseline, saturating each drive at 0..=1 before the optional baroreflex | Cardiac |
| Respiratory sinus modulation | Sinusoidal autonomic offset using the respiratory model's actual cycle phase; absent when prescribed frequency or effective tidal volume is zero | No random draws |
| Per-ejection clipped Gaussian factor | Multiplies the configured baseline stroke volume, retaining venous-availability limits and conservation | Circulation |
| Correlated respiratory-rate and tidal-volume factors | Scale prescribed frequency and tidal volume **above dead space** continuously, not the derived gas outputs | Respiratory |

All continuous processes advance on the internal 1 ms cadence, independent of
acquisition/publication rate. Respiratory rate and volume use successive draws
from their shared respiratory stream; changing either process's draw consumption
can change the other's path. Different subsystem streams remain independent,
although physiological coupling (including respiratory sinus modulation) can
legitimately transmit effects between systems.

Means initialize the continuous processes. The stroke factor is 1 until the
first effective ejection and is then held between beats. `patient.variability()`
reports generated input modulation, not measured vitals. It can change on
configuration before those inputs take effect on the next step. Configuring
again explicitly restarts these processes and streams; it does not reset
physiological state, baseline controls/properties, or elapsed time. Disabling
variation likewise takes effect on subsequent steps.

Autonomic process bounds must lie within -1..=1; sinus-modulation amplitude is
in 0..=1. Respiratory-factor bounds must be strictly positive, and stroke-factor
bounds nonnegative. Other mean/deviation/time validation follows the primitives.
Invalid configuration leaves the patient and RNG history unchanged. Numerical
failures in sampling or multi-step acquisition roll back all physiology,
processes, and streams together.

Multiplicative inputs preserve prescribed apnea, zero effective tidal volume,
and zero stroke volume. Pulseless rhythms do not draw strokes or gain ejection.
Named rhythms retain their existing autonomic sensitivity: these processes do
not replace AF/VF or ectopy mechanisms, and fixed-rate presets are not forced to
follow sinus variability. No noise is added to ECG leads by patient variability;
the shared electrical sources still determine every lead. Optional sensor
artifacts use the separate `SensorArtifacts` stream (see the
[ECG waveform documentation](../../physiology/cardiac/waveform.md)) and must
not consume physiological randomness.

The defaults are illustrative, not fitted population statistics. They do not
repair fixed-stroke mechanics or missing feedback and do not add instrument
artifacts beyond the separately configured ECG sensor model, plethysmography,
or capnography. Sensor-artifact noise keeps its own stream so disabling it or
changing its parameters cannot perturb physiological RNG history.
See the [completion plan](../roadmap.md). No Perlin noise dependency is required.
