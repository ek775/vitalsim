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

These primitives are not yet connected to `Patient` or system outputs.
Future models may use physiological
state to configure variability, generate coherent waveforms (sharing cardiac
activity across ECG leads), and add sensor artifacts separately. No Perlin
noise dependency is needed for this initial statistical foundation.
