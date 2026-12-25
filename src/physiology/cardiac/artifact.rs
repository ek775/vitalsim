//! Opt-in sensor-acquisition artifacts applied to projected ECG voltages.
//!
//! Real recordings always contain electrode/skin noise, slow baseline wander,
//! and intermittent motion artifact. Measured from MIT-BIH Arrhythmia Database
//! MLII leads, broadband residual noise is roughly 0.1-0.45 mV RMS for typical
//! records (cleanest ~0.12 mV; noisy up to ~0.44 mV), and the PhysioNet Noise
//! Stress Test Database demonstrates severities far beyond that by adding EMG
//! noise at 0-18 dB SNR. This module reproduces those qualitative degrees from
//! its own random stream; it never modifies physiology and is disabled by
//! default so deterministic references stay exact.
use std::time::Duration;

use rand::RngExt;

use crate::physiology::stochastic::RandomSource;
use rand_distr::{Distribution, StandardNormal};

use crate::physiology::{InputError, coupling::next_time, input::nonnegative};

use super::ecg::{EcgSample, finite};

/// Severity presets mapped to measured real-record noise levels.
///
/// `broadband_rms_mv` is the white electrode/skin noise sigma; `wander_rms_mv`
/// is the slow baseline-wander deviation (mostly below 1 Hz); `motion_rate_hz`
/// is the Poisson rate of brief motion bursts, each lasting ~0.3-1.2 s with a
/// burst amplitude near `motion_amplitude_mv`. Values follow the distributions
/// measured in `references/REAL_REFERENCE_TARGETS.md`; they are teaching
/// settings, not fitted device noise statistics.
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema
)]
#[serde(deny_unknown_fields)]
pub struct EcgArtifactParameters {
    pub broadband_rms_mv: f64,
    pub wander_rms_mv: f64,
    /// Mean-reversion time constant of the baseline-wander process.
    pub wander_correlation_s: f64,
    pub motion_rate_hz: f64,
    pub motion_amplitude_mv: f64,
}

impl Default for EcgArtifactParameters {
    fn default() -> Self {
        Self::moderate()
    }
}

impl EcgArtifactParameters {
    /// Below the cleanest measured MIT-BIH records (~0.12 mV residual noise).
    pub fn clean() -> Self {
        Self {
            broadband_rms_mv: 0.02,
            wander_rms_mv: 0.01,
            wander_correlation_s: 8.0,
            motion_rate_hz: 0.0,
            motion_amplitude_mv: 0.0,
        }
    }

    /// Typical quiet adult recording (MIT-BIH clean NSR band).
    pub fn mild() -> Self {
        Self {
            broadband_rms_mv: 0.08,
            wander_rms_mv: 0.05,
            wander_correlation_s: 6.0,
            motion_rate_hz: 0.02,
            motion_amplitude_mv: 0.15,
        }
    }

    /// Noisy real-world recording; measured MIT-BIH residual noise band.
    pub fn moderate() -> Self {
        Self {
            broadband_rms_mv: 0.25,
            wander_rms_mv: 0.15,
            wander_correlation_s: 4.0,
            motion_rate_hz: 0.05,
            motion_amplitude_mv: 0.35,
        }
    }

    /// Heavy artifact comparable to the Noise Stress Test Database 0-6 dB band.
    pub fn heavy() -> Self {
        Self {
            broadband_rms_mv: 0.7,
            wander_rms_mv: 0.4,
            wander_correlation_s: 3.0,
            motion_rate_hz: 0.12,
            motion_amplitude_mv: 0.8,
        }
    }

    fn validate(&self) -> Result<(), InputError> {
        nonnegative("ecg_artifact_broadband_rms_mv", self.broadband_rms_mv)?;
        nonnegative("ecg_artifact_wander_rms_mv", self.wander_rms_mv)?;
        nonnegative("ecg_artifact_motion_rate_hz", self.motion_rate_hz)?;
        nonnegative("ecg_artifact_motion_amplitude_mv", self.motion_amplitude_mv)?;
        if !self.wander_correlation_s.is_finite() || self.wander_correlation_s <= 0.0 {
            return Err(InputError {
                field: "ecg_artifact_wander_correlation_s",
            });
        }
        Ok(())
    }
}

/// Bounded Ornstein-Uhlenbeck baseline wander plus per-step Gaussian noise.
#[derive(Debug, Clone, PartialEq)]
pub struct EcgArtifactModel {
    parameters: EcgArtifactParameters,
    elapsed: Duration,
    wander_mv: f64,
    motion_remaining_ms: u64,
    motion_amplitude_mv: f64,
}

impl EcgArtifactModel {
    pub fn new(parameters: EcgArtifactParameters) -> Result<Self, InputError> {
        parameters.validate()?;
        Ok(Self {
            parameters,
            elapsed: Duration::ZERO,
            wander_mv: 0.0,
            motion_remaining_ms: 0,
            motion_amplitude_mv: 0.0,
        })
    }

    pub fn parameters(&self) -> EcgArtifactParameters {
        self.parameters
    }

    /// Current baseline-wander offset, for inspection and tests.
    pub fn wander(&self) -> f64 {
        self.wander_mv
    }

    /// Advance exactly one millisecond of artifact state.
    pub fn advance(
        &mut self,
        random: &mut RandomSource,
    ) -> Result<(), InputError> {
        next_time(self.elapsed, Duration::from_millis(1))?;
        self.elapsed = next_time(self.elapsed, Duration::from_millis(1))?;
        let dt = Duration::from_millis(1);
        if self.parameters.wander_rms_mv > 0.0 {
            let ratio = dt.as_secs_f64() / self.parameters.wander_correlation_s;
            let decay = (-ratio).exp();
            let deviation = self.parameters.wander_rms_mv * (-(-2.0 * ratio).exp_m1()).sqrt();
            let normal: f64 = if deviation == 0.0 {
                0.0
            } else {
                StandardNormal.sample(random.generator())
            };
            self.wander_mv = decay * self.wander_mv + deviation * normal;
        } else {
            self.wander_mv = 0.0;
        }
        if self.motion_remaining_ms == 0
            && self.parameters.motion_rate_hz > 0.0
            && random.generator().random_bool(self.parameters.motion_rate_hz / 1_000.0)
        {
            self.motion_remaining_ms = random.generator().random_range(300..=1_200);
            self.motion_amplitude_mv =
                self.parameters.motion_amplitude_mv * random.generator().random_range(0.5..=1.5);
        } else if self.motion_remaining_ms > 0 {
            self.motion_remaining_ms -= 1;
        }
        Ok(())
    }

    /// Additive artifact offset for one lead at the current millisecond.
    ///
    /// Broadband noise is drawn independently per lead (real electrode noise is
    /// uncorrelated between channels); baseline wander and motion bursts are
    /// shared because they act on the whole recording.
    pub fn sample_mv(
        &mut self,
        random: &mut RandomSource,
    ) -> Result<f64, InputError> {
        let mut offset = self.wander_mv;
        if self.motion_remaining_ms > 0 {
            offset += self.motion_amplitude_mv
                * (std::f64::consts::TAU * 3.0 * self.elapsed.as_secs_f64()).sin()
                * random.generator().random_range(0.6..=1.4);
        }
        if self.parameters.broadband_rms_mv > 0.0 {
            let normal: f64 = StandardNormal.sample(random.generator());
            offset += self.parameters.broadband_rms_mv * normal;
        }
        finite("ecg_artifact_offset_mv", &[offset])?;
        Ok(offset)
    }

    /// Apply this millisecond's artifact offsets to every lead of a raw sample.
    pub fn apply(
        &mut self,
        random: &mut RandomSource,
        sample: &EcgSample,
    ) -> Result<EcgSample, InputError> {
        let mut leads_mv = [0.0; 12];
        for (voltage, lead) in sample.leads_mv.iter().zip(&mut leads_mv) {
            *lead = voltage + self.sample_mv(random)?;
        }
        EcgSample::from_electrodes(sample.elapsed, sample.electrodes_mv).map(|mut corrupted| {
            corrupted.leads_mv = leads_mv;
            corrupted
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physiology::stochastic::{RandomSeed, RandomStream};

    fn source(seed: u64) -> RandomSource {
        RandomSeed(seed).stream(RandomStream::SensorArtifacts)
    }

    #[test]
    fn disabled_parameters_leave_voltages_unchanged() {
        let mut model = EcgArtifactModel::new(EcgArtifactParameters {
            broadband_rms_mv: 0.0,
            wander_rms_mv: 0.0,
            motion_rate_hz: 0.0,
            motion_amplitude_mv: 0.0,
            wander_correlation_s: 1.0,
        })
        .unwrap();
        let mut random = source(7);
        let sample = EcgSample::from_electrodes(Duration::ZERO, [0.1; 10]).unwrap();
        let corrupted = model.apply(&mut random, &sample).unwrap();
        assert_eq!(corrupted.leads_mv, sample.leads_mv);
    }

    #[test]
    fn artifact_statistics_match_the_measured_real_record_bands() {
        // Moderate setting should sit inside the MIT-BIH measured residual band.
        // The wander process correlates over seconds, so the sample mean needs
        // a long run for its standard error (~wander_rms/sqrt(samples/tau)).
        let mut model = EcgArtifactModel::new(EcgArtifactParameters::moderate()).unwrap();
        let mut random = source(42);
        let mut sum = 0.0;
        let mut squares = 0.0;
        let samples = 2_000_000;
        for _ in 0..samples {
            model.advance(&mut random).unwrap();
            let value = model.sample_mv(&mut random).unwrap();
            sum += value;
            squares += value * value;
        }
        let mean = sum / samples as f64;
        let rms = (squares / samples as f64 - mean * mean).sqrt();
        assert!(mean.abs() < 0.02, "{mean}");
        assert!((0.2..=0.5).contains(&rms), "{rms}");
    }

    #[test]
    fn artifacts_are_reproducible_from_their_own_seed_and_independent_of_physiology() {
        let parameters = EcgArtifactParameters::heavy();
        let mut a = EcgArtifactModel::new(parameters).unwrap();
        let mut b = EcgArtifactModel::new(parameters).unwrap();
        let sample = EcgSample::from_electrodes(Duration::ZERO, [0.0; 10]).unwrap();
        for _ in 0..1_000 {
            a.advance(&mut source(1)).unwrap();
            b.advance(&mut source(1)).unwrap();
            assert_eq!(
                a.apply(&mut source(2), &sample).unwrap().leads_mv,
                b.apply(&mut source(2), &sample).unwrap().leads_mv
            );
        }
        // Different seeds produce different noise; identical parameters keep it bounded.
        let mut c = EcgArtifactModel::new(parameters).unwrap();
        c.advance(&mut source(9)).unwrap();
        assert_ne!(
            c.apply(&mut source(9), &sample).unwrap().leads_mv,
            a.apply(&mut source(2), &sample).unwrap().leads_mv
        );
    }

    #[test]
    fn invalid_parameters_are_rejected_atomically() {
        for parameters in [
            EcgArtifactParameters {
                broadband_rms_mv: -1.0,
                ..EcgArtifactParameters::default()
            },
            EcgArtifactParameters {
                wander_correlation_s: 0.0,
                ..EcgArtifactParameters::default()
            },
            EcgArtifactParameters {
                motion_rate_hz: f64::NAN,
                ..EcgArtifactParameters::default()
            },
        ] {
            assert!(EcgArtifactModel::new(parameters).is_err());
        }
    }
}
