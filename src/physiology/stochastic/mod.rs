use std::time::Duration;

use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;
use rand_distr::{Distribution, StandardNormal};

use super::{InputError, input::nonnegative};

/// Independent streams keep sensor sampling from changing physiological randomness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RandomStream {
    Cardiac,
    Circulation,
    Respiratory,
    SensorArtifacts,
    ScenarioEvents,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RandomSeed(pub u64);

impl RandomSeed {
    pub fn stream(self, stream: RandomStream) -> RandomSource {
        let mut rng = ChaCha8Rng::seed_from_u64(self.0);
        let id = match stream {
            RandomStream::Cardiac => 0,
            RandomStream::Circulation => 1,
            RandomStream::Respiratory => 2,
            RandomStream::SensorArtifacts => 3,
            RandomStream::ScenarioEvents => 4,
        };
        rng.set_stream(id);
        tracing::debug!(?stream, "Random stream initialized");
        RandomSource { rng }
    }
}

/// Caller-owned RNG; no wall-clock seeds or global random state.
#[derive(Debug, Clone, PartialEq)]
pub struct RandomSource {
    rng: ChaCha8Rng,
}

impl RandomSource {
    /// Borrow the underlying generator for crate-internal signal processing.
    pub(crate) fn generator(&mut self) -> &mut ChaCha8Rng {
        &mut self.rng
    }
}

/// Bounds use the same units as the affected signal.
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Bounds {
    pub min: f64,
    pub max: f64,
}

impl Bounds {
    fn validate(self) -> Result<(), InputError> {
        if !self.min.is_finite() || !self.max.is_finite() || self.min > self.max {
            return Err(InputError { field: "bounds" });
        }
        Ok(())
    }

    fn constrain(self, value: f64) -> f64 {
        value.clamp(self.min, self.max)
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct GaussianParameters {
    pub mean: f64,
    pub standard_deviation: f64,
    pub bounds: Bounds,
}

impl GaussianParameters {
    pub(crate) fn validate(self) -> Result<(), InputError> {
        self.bounds.validate()?;
        if !self.mean.is_finite() || self.mean < self.bounds.min || self.mean > self.bounds.max {
            return Err(InputError { field: "mean" });
        }
        nonnegative("standard_deviation", self.standard_deviation)
    }
}

impl RandomSource {
    /// Independent Gaussian draw, clipped at bounds (not a truncated normal).
    /// Intended for per-event variability, not continuous waveform generation.
    #[tracing::instrument(
        name = "stochastic.gaussian",
        level = "trace",
        skip_all,
        err(level = "WARN")
    )]
    pub fn gaussian(&mut self, input: GaussianParameters) -> Result<f64, InputError> {
        input.validate()?;
        if input.standard_deviation == 0.0 {
            return Ok(input.mean);
        }
        let normal: f64 = StandardNormal.sample(&mut self.rng);
        Ok(input
            .bounds
            .constrain(input.standard_deviation.mul_add(normal, input.mean)))
    }

    /// Probability of at least one Poisson event over the supplied interval.
    /// This reports occurrence, not the number of events.
    #[tracing::instrument(
        name = "stochastic.event",
        level = "trace",
        skip_all,
        err(level = "WARN")
    )]
    pub fn event(&mut self, rate_per_second: f64, dt: Duration) -> Result<bool, InputError> {
        nonnegative("rate_per_second", rate_per_second)?;
        if rate_per_second == 0.0 || dt.is_zero() {
            return Ok(false);
        }
        let probability = -(-rate_per_second * dt.as_secs_f64()).exp_m1();
        Ok(self.rng.random::<f64>() < probability)
    }
}

/// Bounded Ornstein-Uhlenbeck-style variability around a condition-driven mean.
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct MeanRevertingParameters {
    pub mean: f64,
    /// Unbounded process's long-run standard deviation, in signal units.
    pub standard_deviation: f64,
    /// Correlation time; larger values produce slower variation.
    pub correlation_time: Duration,
    pub bounds: Bounds,
}

impl MeanRevertingParameters {
    fn validate(self) -> Result<(), InputError> {
        GaussianParameters {
            mean: self.mean,
            standard_deviation: self.standard_deviation,
            bounds: self.bounds,
        }
        .validate()?;
        if self.correlation_time.is_zero() {
            return Err(InputError {
                field: "correlation_time",
            });
        }
        Ok(())
    }
}

/// A scalar variability process, not a physiological or sensor model itself.
#[derive(Debug, Clone, PartialEq)]
pub struct MeanRevertingNoise {
    parameters: MeanRevertingParameters,
    value: f64,
}

impl MeanRevertingNoise {
    #[tracing::instrument(
        name = "stochastic.mean_reverting.new",
        level = "debug",
        skip_all,
        err(level = "WARN")
    )]
    pub fn new(parameters: MeanRevertingParameters, initial: f64) -> Result<Self, InputError> {
        parameters.validate()?;
        if !initial.is_finite()
            || initial < parameters.bounds.min
            || initial > parameters.bounds.max
        {
            return Err(InputError { field: "initial" });
        }
        tracing::debug!("Mean-reverting noise initialized");
        Ok(Self {
            parameters,
            value: initial,
        })
    }

    pub fn value(&self) -> f64 {
        self.value
    }

    /// Change condition-driven noise parameters without resetting RNG state.
    /// The current value is constrained to the new bounds.
    #[tracing::instrument(
        name = "stochastic.mean_reverting.simulation_parameters",
        level = "debug",
        skip_all,
        err(level = "WARN")
    )]
    pub fn simulation_parameters(
        &mut self,
        input: MeanRevertingParameters,
    ) -> Result<(), InputError> {
        input.validate()?;
        self.parameters = input;
        self.value = input.bounds.constrain(self.value);
        tracing::debug!("Noise parameters updated");
        Ok(())
    }
}

/// Shared stepping contract for future continuous variability processes.
pub trait NoiseProcess {
    fn sample(&mut self, dt: Duration, random: &mut RandomSource) -> f64;
}

impl NoiseProcess for MeanRevertingNoise {
    fn sample(&mut self, dt: Duration, random: &mut RandomSource) -> f64 {
        if dt.is_zero() {
            return self.value;
        }
        let ratio = dt.as_secs_f64() / self.parameters.correlation_time.as_secs_f64();
        let decay = (-ratio).exp();
        // Exact unbounded OU transition; clipping changes statistics at the bounds.
        let deviation = self.parameters.standard_deviation * (-(-2.0 * ratio).exp_m1()).sqrt();
        let normal: f64 = if deviation == 0.0 {
            0.0
        } else {
            StandardNormal.sample(&mut random.rng)
        };
        let center = decay * self.value + (1.0 - decay) * self.parameters.mean;
        self.value = self
            .parameters
            .bounds
            .constrain(deviation.mul_add(normal, center));
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parameters() -> MeanRevertingParameters {
        MeanRevertingParameters {
            mean: 80.0,
            standard_deviation: 2.0,
            correlation_time: Duration::from_secs(1),
            bounds: Bounds {
                min: 0.0,
                max: 200.0,
            },
        }
    }

    #[test]
    fn seeded_streams_replay_and_are_independent() {
        let mut a = RandomSeed(42).stream(RandomStream::Cardiac);
        let mut b = RandomSeed(42).stream(RandomStream::Cardiac);
        let mut sensor = RandomSeed(42).stream(RandomStream::SensorArtifacts);
        let mut other = RandomSeed(43).stream(RandomStream::Cardiac);
        let mut noise_a = MeanRevertingNoise::new(parameters(), 80.0).unwrap();
        let mut noise_b = noise_a.clone();
        let mut noise_other = noise_a.clone();
        for _ in 0..1000 {
            sensor.rng.random::<f64>();
            let value = noise_a.sample(Duration::from_millis(1), &mut a);
            assert_eq!(value, noise_b.sample(Duration::from_millis(1), &mut b));
            assert_ne!(
                value,
                noise_other.sample(Duration::from_millis(1), &mut other)
            );
            assert!(value.is_finite() && (0.0..=200.0).contains(&value));
        }
        assert_ne!(a.rng.random::<u64>(), sensor.rng.random::<u64>());
    }

    #[test]
    fn zero_time_does_not_advance_process_or_rng() {
        let mut random = RandomSeed(1).stream(RandomStream::Respiratory);
        let mut untouched = random.clone();
        let mut noise = MeanRevertingNoise::new(parameters(), 75.0).unwrap();
        assert_eq!(noise.sample(Duration::ZERO, &mut random), 75.0);
        assert!(!random.event(10.0, Duration::ZERO).unwrap());
        assert!(!random.event(0.0, Duration::from_secs(1)).unwrap());
        assert_eq!(random.rng.random::<u64>(), untouched.rng.random::<u64>());
    }

    #[test]
    fn deterministic_relaxation_uses_seconds_and_bounds() {
        let mut random = RandomSeed(1).stream(RandomStream::Circulation);
        let mut noise = MeanRevertingNoise::new(
            MeanRevertingParameters {
                standard_deviation: 0.0,
                ..parameters()
            },
            100.0,
        )
        .unwrap();
        let value = noise.sample(Duration::from_secs(1), &mut random);
        assert!((value - (80.0 + 20.0 * (-1.0_f64).exp())).abs() < 1e-12);
        noise
            .simulation_parameters(MeanRevertingParameters {
                mean: 50.0,
                bounds: Bounds {
                    min: 40.0,
                    max: 60.0,
                },
                ..parameters()
            })
            .unwrap();
        assert_eq!(noise.value(), 60.0);
    }

    #[test]
    fn process_has_expected_variance_and_temporal_correlation() {
        let mut random = RandomSeed(123).stream(RandomStream::Respiratory);
        let mut noise = MeanRevertingNoise::new(
            MeanRevertingParameters {
                mean: 0.0,
                standard_deviation: 1.0,
                correlation_time: Duration::from_millis(100),
                bounds: Bounds {
                    min: -100.0,
                    max: 100.0,
                },
            },
            0.0,
        )
        .unwrap();
        let dt = Duration::from_millis(10);
        for _ in 0..1000 {
            noise.sample(dt, &mut random);
        }
        let mut sum = 0.0;
        let mut squares = 0.0;
        let mut cross = 0.0;
        let mut previous = noise.value();
        for _ in 0..100_000 {
            let value = noise.sample(dt, &mut random);
            sum += value;
            squares += value * value;
            cross += previous * value;
            previous = value;
        }
        let mean = sum / 100_000.0;
        let variance = squares / 100_000.0 - mean * mean;
        let correlation = (cross / 100_000.0 - mean * mean) / variance;
        assert!(mean.abs() < 0.05);
        assert!((variance - 1.0).abs() < 0.08);
        assert!((correlation - (-0.1_f64).exp()).abs() < 0.02);
    }

    #[test]
    fn invalid_inputs_preserve_process_and_random_state() {
        let mut random = RandomSeed(1).stream(RandomStream::ScenarioEvents);
        let mut untouched = random.clone();
        let mut noise = MeanRevertingNoise::new(parameters(), 80.0).unwrap();
        let before = noise.clone();
        for input in [
            MeanRevertingParameters {
                mean: f64::NAN,
                ..parameters()
            },
            MeanRevertingParameters {
                standard_deviation: -1.0,
                ..parameters()
            },
            MeanRevertingParameters {
                correlation_time: Duration::ZERO,
                ..parameters()
            },
            MeanRevertingParameters {
                bounds: Bounds {
                    min: 100.0,
                    max: 0.0,
                },
                ..parameters()
            },
        ] {
            assert!(MeanRevertingNoise::new(input, 80.0).is_err());
            assert!(noise.simulation_parameters(input).is_err());
            assert_eq!(noise, before);
        }
        assert!(MeanRevertingNoise::new(parameters(), f64::INFINITY).is_err());
        assert!(random.event(-1.0, Duration::from_millis(1)).is_err());
        assert!(
            random
                .gaussian(GaussianParameters {
                    mean: 0.0,
                    standard_deviation: f64::NAN,
                    bounds: Bounds {
                        min: -1.0,
                        max: 1.0
                    },
                })
                .is_err()
        );
        assert_eq!(random.rng.random::<u64>(), untouched.rng.random::<u64>());
    }

    #[test]
    fn gaussian_is_bounded_and_events_follow_interval_probability() {
        let mut random = RandomSeed(7).stream(RandomStream::ScenarioEvents);
        let mut count = 0;
        for _ in 0..20_000 {
            let value = random
                .gaussian(GaussianParameters {
                    mean: 0.0,
                    standard_deviation: 5.0,
                    bounds: Bounds {
                        min: -1.0,
                        max: 1.0,
                    },
                })
                .unwrap();
            assert!((-1.0..=1.0).contains(&value));
            if random.event(1.0, Duration::from_secs(1)).unwrap() {
                count += 1;
            }
        }
        let fraction = f64::from(count) / 20_000.0;
        assert!((fraction - (1.0 - (-1.0_f64).exp())).abs() < 0.02);
    }
}
