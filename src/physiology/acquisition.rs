//! Acquisition cadence and requested ECG bandwidth, independent of solver timing.
//!
//! Bandwidths are metadata only: physiological snapshots are not ECG waveforms.
use std::time::Duration;

use super::{InputError, PatientOutput, input::nonnegative};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EcgDevice {
    Lifepak35,
    Zoll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EcgMode {
    Diagnostic,
    DiagnosticFiltered,
    ArchivedRhythm,
    ArchivedRhythmLimited,
    Pads,
}

/// Requested acquisition settings, not a clinically validated device emulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EcgAcquisitionParameters {
    pub sample_rate_hz: u32,
    pub low_cutoff_hz: f64,
    pub high_cutoff_hz: f64,
}

impl EcgAcquisitionParameters {
    /// Presets from the supplied device comparison, not verified manufacturer specs.
    /// ZOLL archive defaults to 250 Hz and pads to 0.67-20 Hz; edit for variants.
    pub fn for_device(device: EcgDevice, mode: EcgMode) -> Self {
        let diagnostic = matches!(mode, EcgMode::Diagnostic | EcgMode::DiagnosticFiltered);
        let sample_rate_hz = if diagnostic {
            500
        } else {
            match device {
                EcgDevice::Lifepak35 => 125,
                EcgDevice::Zoll => 250,
            }
        };
        let (low_cutoff_hz, high_cutoff_hz) = match (device, mode) {
            (_, EcgMode::Diagnostic) => (0.05, 150.0),
            (_, EcgMode::DiagnosticFiltered) => (0.05, 40.0),
            (EcgDevice::Lifepak35, EcgMode::ArchivedRhythm) => (0.5, 40.0),
            (EcgDevice::Lifepak35, EcgMode::ArchivedRhythmLimited) => (1.0, 30.0),
            (EcgDevice::Lifepak35, EcgMode::Pads) => (2.5, 30.0),
            (EcgDevice::Zoll, EcgMode::ArchivedRhythm) => (0.67, 40.0),
            (EcgDevice::Zoll, EcgMode::ArchivedRhythmLimited | EcgMode::Pads) => (0.67, 20.0),
        };
        Self {
            sample_rate_hz,
            low_cutoff_hz,
            high_cutoff_hz,
        }
    }

    /// Validate supported cadence and a finite, positive band below Nyquist.
    pub fn validate(self) -> Result<(), InputError> {
        if !matches!(self.sample_rate_hz, 125 | 250 | 500) {
            return Err(InputError {
                field: "ecg_sample_rate_hz",
            });
        }
        nonnegative("ecg_low_cutoff_hz", self.low_cutoff_hz)?;
        nonnegative("ecg_high_cutoff_hz", self.high_cutoff_hz)?;
        if self.low_cutoff_hz == 0.0 || self.low_cutoff_hz >= self.high_cutoff_hz {
            return Err(InputError {
                field: "ecg_low_cutoff_hz",
            });
        }
        if self.high_cutoff_hz >= f64::from(self.sample_rate_hz) / 2.0 {
            return Err(InputError {
                field: "ecg_high_cutoff_hz",
            });
        }
        Ok(())
    }

    pub fn sample_period(self) -> Result<Duration, InputError> {
        self.validate()?;
        Ok(Duration::from_millis(u64::from(
            1_000 / self.sample_rate_hz,
        )))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PatientAcquisition {
    pub parameters: EcgAcquisitionParameters,
    /// Snapshot at the acquisition boundary; per-step fields still describe 1 ms.
    pub output: PatientOutput,
    /// Events across the entire acquisition interval, including between boundaries.
    pub atrial_activations: u64,
    pub ventricular_activations: u64,
}
