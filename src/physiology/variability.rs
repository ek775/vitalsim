//! Opt-in reduced-order physiological variation, not sensor noise or clinical statistics.
use std::time::Duration;

use super::{
    InputError,
    coupling::fraction,
    stochastic::{
        Bounds, GaussianParameters, MeanRevertingNoise, MeanRevertingParameters, NoiseProcess,
        RandomSeed, RandomSource, RandomStream,
    },
};

/// Illustrative, editable distributions; bounds clip rather than truncate draws.
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct PatientVariabilityParameters {
    /// Add to sympathetic drive and subtract from parasympathetic drive.
    pub autonomic_balance: MeanRevertingParameters,
    /// Multiplier drawn only on an effective ejection.
    pub stroke_volume_factor: GaussianParameters,
    pub respiratory_rate_factor: MeanRevertingParameters,
    /// Multiplies tidal volume above dead space, preserving zero ventilation.
    pub tidal_volume_factor: MeanRevertingParameters,
    /// Amplitude of respiratory-phase sinusoidal autonomic modulation, in 0..=1.
    pub respiratory_sinus_arrhythmia: f64,
}

impl Default for PatientVariabilityParameters {
    fn default() -> Self {
        Self {
            autonomic_balance: MeanRevertingParameters {
                mean: 0.0,
                standard_deviation: 0.015,
                correlation_time: Duration::from_secs(4),
                bounds: Bounds {
                    min: -0.08,
                    max: 0.08,
                },
            },
            stroke_volume_factor: GaussianParameters {
                mean: 1.0,
                standard_deviation: 0.03,
                bounds: Bounds {
                    min: 0.85,
                    max: 1.15,
                },
            },
            respiratory_rate_factor: MeanRevertingParameters {
                mean: 1.0,
                standard_deviation: 0.03,
                correlation_time: Duration::from_secs(10),
                bounds: Bounds {
                    min: 0.85,
                    max: 1.15,
                },
            },
            tidal_volume_factor: MeanRevertingParameters {
                mean: 1.0,
                standard_deviation: 0.04,
                correlation_time: Duration::from_secs(6),
                bounds: Bounds { min: 0.8, max: 1.2 },
            },
            respiratory_sinus_arrhythmia: 0.02,
        }
    }
}

impl PatientVariabilityParameters {
    /// Illustrative pronounced-RSA teaching profile, not a population-normal distribution.
    pub fn pronounced_respiratory() -> Self {
        let baseline = Self::default();
        Self {
            respiratory_sinus_arrhythmia: 0.18,
            autonomic_balance: MeanRevertingParameters {
                standard_deviation: 0.01,
                bounds: Bounds {
                    min: -0.02,
                    max: 0.02,
                },
                ..baseline.autonomic_balance
            },
            respiratory_rate_factor: MeanRevertingParameters {
                standard_deviation: 0.12,
                correlation_time: Duration::from_secs(8),
                bounds: Bounds {
                    min: 0.8,
                    max: 1.25,
                },
                ..baseline.respiratory_rate_factor
            },
            tidal_volume_factor: MeanRevertingParameters {
                standard_deviation: 0.24,
                correlation_time: Duration::from_secs(20),
                bounds: Bounds { min: 0.6, max: 1.4 },
                ..baseline.tidal_volume_factor
            },
            ..baseline
        }
    }
}

/// Latest generated modulation; the stroke factor is held between ejections.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PatientVariation {
    /// Includes both stochastic balance and respiratory-phase modulation.
    pub autonomic_balance: f64,
    pub stroke_volume_factor: f64,
    pub respiratory_rate_factor: f64,
    pub tidal_volume_factor: f64,
}

impl Default for PatientVariation {
    fn default() -> Self {
        Self {
            autonomic_balance: 0.0,
            stroke_volume_factor: 1.0,
            respiratory_rate_factor: 1.0,
            tidal_volume_factor: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PatientVariability {
    seed: RandomSeed,
    parameters: PatientVariabilityParameters,
    autonomic: MeanRevertingNoise,
    respiratory_rate: MeanRevertingNoise,
    tidal_volume: MeanRevertingNoise,
    stroke_parameters: GaussianParameters,
    respiratory_sinus_arrhythmia: f64,
    cardiac_random: RandomSource,
    circulation_random: RandomSource,
    respiratory_random: RandomSource,
    output: PatientVariation,
}

impl PatientVariability {
    pub(crate) fn new(
        seed: RandomSeed,
        parameters: PatientVariabilityParameters,
    ) -> Result<Self, InputError> {
        let autonomic = MeanRevertingNoise::new(
            parameters.autonomic_balance,
            parameters.autonomic_balance.mean,
        )?;
        let respiratory_rate = MeanRevertingNoise::new(
            parameters.respiratory_rate_factor,
            parameters.respiratory_rate_factor.mean,
        )?;
        let tidal_volume = MeanRevertingNoise::new(
            parameters.tidal_volume_factor,
            parameters.tidal_volume_factor.mean,
        )?;
        if parameters.autonomic_balance.bounds.min < -1.0
            || parameters.autonomic_balance.bounds.max > 1.0
        {
            return Err(InputError {
                field: "autonomic_balance_bounds",
            });
        }

        for (field, bounds) in [
            (
                "respiratory_rate_factor",
                parameters.respiratory_rate_factor.bounds,
            ),
            ("tidal_volume_factor", parameters.tidal_volume_factor.bounds),
        ] {
            if bounds.min <= 0.0 {
                return Err(InputError { field });
            }
        }
        fraction(
            "respiratory_sinus_arrhythmia",
            parameters.respiratory_sinus_arrhythmia,
        )?;
        parameters.stroke_volume_factor.validate()?;
        if parameters.stroke_volume_factor.bounds.min < 0.0 {
            return Err(InputError {
                field: "stroke_volume_factor",
            });
        }
        let output = PatientVariation {
            autonomic_balance: autonomic.value(),
            respiratory_rate_factor: respiratory_rate.value(),
            tidal_volume_factor: tidal_volume.value(),
            ..PatientVariation::default()
        };
        Ok(Self {
            seed,
            parameters,
            autonomic,
            respiratory_rate,
            tidal_volume,
            stroke_parameters: parameters.stroke_volume_factor,
            respiratory_sinus_arrhythmia: parameters.respiratory_sinus_arrhythmia,
            cardiac_random: seed.stream(RandomStream::Cardiac),
            circulation_random: seed.stream(RandomStream::Circulation),
            respiratory_random: seed.stream(RandomStream::Respiratory),
            output,
        })
    }

    pub(crate) fn advance(
        &mut self,
        dt: Duration,
        breath_phase: f64,
        ventilating: bool,
    ) -> PatientVariation {
        let respiratory_modulation = if ventilating {
            self.respiratory_sinus_arrhythmia * (std::f64::consts::TAU * breath_phase).sin()
        } else {
            0.0
        };
        self.output.autonomic_balance =
            self.autonomic.sample(dt, &mut self.cardiac_random) + respiratory_modulation;
        self.output.respiratory_rate_factor = self
            .respiratory_rate
            .sample(dt, &mut self.respiratory_random);
        self.output.tidal_volume_factor =
            self.tidal_volume.sample(dt, &mut self.respiratory_random);
        self.output
    }

    pub(crate) fn configuration(&self) -> (RandomSeed, PatientVariabilityParameters) {
        (self.seed, self.parameters)
    }

    pub(crate) fn next_stroke_factor(&mut self) -> Result<f64, InputError> {
        self.output.stroke_volume_factor =
            self.circulation_random.gaussian(self.stroke_parameters)?;
        Ok(self.output.stroke_volume_factor)
    }

    pub(crate) fn output(&self) -> PatientVariation {
        self.output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integrated_patterns_preserve_configured_statistics_away_from_bounds() {
        let parameters = PatientVariabilityParameters {
            respiratory_sinus_arrhythmia: 0.0,
            ..PatientVariabilityParameters::default()
        };
        let mut variability = PatientVariability::new(RandomSeed(123), parameters).unwrap();
        let dt = Duration::from_millis(100);
        for _ in 0..1_000 {
            variability.advance(dt, 0.0, true);
        }
        let mut sums = [0.0; 4];
        let mut squares = [0.0; 4];
        let mut cross = 0.0;
        let mut previous_rate = variability.output().respiratory_rate_factor;
        for _ in 0..100_000 {
            let output = variability.advance(dt, 0.0, true);
            let stroke = variability.next_stroke_factor().unwrap();
            let values = [
                output.autonomic_balance,
                output.respiratory_rate_factor,
                output.tidal_volume_factor,
                stroke,
            ];
            for index in 0..values.len() {
                sums[index] += values[index];
                squares[index] += values[index] * values[index];
            }
            cross += previous_rate * output.respiratory_rate_factor;
            previous_rate = output.respiratory_rate_factor;
        }
        for (index, (expected_mean, expected_sd)) in
            [(0.0, 0.015), (1.0, 0.03), (1.0, 0.04), (1.0, 0.03)]
                .into_iter()
                .enumerate()
        {
            let mean = sums[index] / 100_000.0;
            let variance = squares[index] / 100_000.0 - mean * mean;
            assert!((mean - expected_mean).abs() < 0.005, "{index}: {mean}");
            assert!(
                (variance.sqrt() - expected_sd).abs() < expected_sd * 0.2,
                "{index}: {variance}"
            );
        }
        let mean = sums[1] / 100_000.0;
        let variance = squares[1] / 100_000.0 - mean * mean;
        let correlation = (cross / 100_000.0 - mean * mean) / variance;
        assert!((correlation - (-0.01_f64).exp()).abs() < 0.01);
    }
}
