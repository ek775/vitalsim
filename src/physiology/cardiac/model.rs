//! Deterministic SA/AV pacing scaffold. This is not an ECG or diagnostic model.
use std::time::Duration;
use std::{fmt, str::FromStr};

use crate::physiology::{InputError, coupling::fraction, input::nonnegative};

/// Supported teaching scenarios; these are illustrative, not diagnostic criteria.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rhythm {
    NormalSinus,
    SinusBradycardia,
    SinusTachycardia,
    JunctionalEscape,
    CompleteAvBlock,
    Asystole,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RhythmParseError;

impl fmt::Display for RhythmParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unsupported cardiac rhythm")
    }
}

impl std::error::Error for RhythmParseError {}

impl FromStr for Rhythm {
    type Err = RhythmParseError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let normalized = name
            .split(|c: char| c.is_ascii_whitespace() || c == '-' || c == '_')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase();
        match normalized.as_str() {
            "normal sinus rhythm" | "normal sinus" => Ok(Self::NormalSinus),
            "sinus bradycardia" => Ok(Self::SinusBradycardia),
            "sinus tachycardia" => Ok(Self::SinusTachycardia),
            "junctional escape rhythm" | "junctional escape" => Ok(Self::JunctionalEscape),
            "complete av block with junctional escape" | "complete av block" => {
                Ok(Self::CompleteAvBlock)
            }
            "asystole" => Ok(Self::Asystole),
            _ => Err(RhythmParseError),
        }
    }
}

/// Rates are bpm, times are milliseconds, and autonomic gains are dimensionless.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PacingParameters {
    pub sa_rate_bpm: f64,
    pub av_escape_rate_bpm: f64,
    pub av_conduction_enabled: bool,
    pub av_delay_ms: f64,
    pub av_refractory_ms: f64,
    pub sympathetic_gain: f64,
    pub parasympathetic_gain: f64,
}

impl Rhythm {
    pub const ALL: [Self; 6] = [
        Self::NormalSinus,
        Self::SinusBradycardia,
        Self::SinusTachycardia,
        Self::JunctionalEscape,
        Self::CompleteAvBlock,
        Self::Asystole,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::NormalSinus => "Normal sinus rhythm",
            Self::SinusBradycardia => "Sinus bradycardia",
            Self::SinusTachycardia => "Sinus tachycardia",
            Self::JunctionalEscape => "Junctional escape rhythm",
            Self::CompleteAvBlock => "Complete AV block with junctional escape",
            Self::Asystole => "Asystole",
        }
    }

    /// An editable starting point, not a clinically validated patient or waveform.
    pub fn parameters(self) -> PacingParameters {
        let mut p = PacingParameters {
            sa_rate_bpm: 75.0,
            av_escape_rate_bpm: 45.0,
            av_conduction_enabled: true,
            av_delay_ms: 150.0,
            av_refractory_ms: 300.0,
            sympathetic_gain: 0.5,
            parasympathetic_gain: 0.5,
        };
        match self {
            Self::NormalSinus => {}
            Self::SinusBradycardia => p.sa_rate_bpm = 45.0,
            Self::SinusTachycardia => p.sa_rate_bpm = 130.0,
            Self::JunctionalEscape => p.sa_rate_bpm = 0.0,
            Self::CompleteAvBlock => p.av_conduction_enabled = false,
            Self::Asystole => {
                p.sa_rate_bpm = 0.0;
                p.av_escape_rate_bpm = 0.0;
                p.av_conduction_enabled = false;
            }
        }
        p
    }
}

impl PacingParameters {
    fn validate(&self) -> Result<(), InputError> {
        nonnegative("sa_rate_bpm", self.sa_rate_bpm)?;
        nonnegative("av_escape_rate_bpm", self.av_escape_rate_bpm)?;
        if self.sa_rate_bpm > 200.0 || self.av_escape_rate_bpm > 300.0 {
            return Err(InputError {
                field: "pacing_rate_bpm",
            });
        }
        nonnegative("av_delay_ms", self.av_delay_ms)?;
        nonnegative("av_refractory_ms", self.av_refractory_ms)?;
        if self.av_delay_ms > 1_000.0 || self.av_refractory_ms > 10_000.0 {
            return Err(InputError {
                field: "av_timing_ms",
            });
        }
        fraction("sympathetic_gain", self.sympathetic_gain)?;
        fraction("parasympathetic_gain", self.parasympathetic_gain)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardiacControls {
    pub sympathetic: f64,
    pub parasympathetic: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VentricularSource {
    ConductedAtrial,
    JunctionalEscape,
}

impl CardiacControls {
    pub(crate) fn validate(&self) -> Result<(), InputError> {
        fraction("sympathetic", self.sympathetic)?;
        fraction("parasympathetic", self.parasympathetic)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardiacModelOutput {
    pub elapsed: Duration,
    pub atrial_activations: u64,
    pub ventricular_activations: u64,
    /// True only during the last step.
    pub atrial_activation: bool,
    /// True only during the last step.
    pub ventricular_activation: bool,
    /// Origin of the last step's activation; absent between events.
    pub ventricular_source: Option<VentricularSource>,
    /// Most recent ventricular interval; remains last measured value during arrest.
    pub last_ventricular_rate_bpm: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CardiacModel {
    parameters: PacingParameters,
    output: CardiacModelOutput,
    sa_phase: f64,
    pending_activation_ms: Option<f64>,
    last_av_input_ms: Option<f64>,
    last_ventricular_ms: Option<f64>,
    escape_reference_ms: f64,
}

impl CardiacModel {
    pub fn new(parameters: PacingParameters) -> Result<Self, InputError> {
        parameters.validate()?;
        Ok(Self {
            parameters,
            output: CardiacModelOutput {
                elapsed: Duration::ZERO,
                atrial_activations: 0,
                ventricular_activations: 0,
                atrial_activation: false,
                ventricular_activation: false,
                ventricular_source: None,
                last_ventricular_rate_bpm: None,
            },
            sa_phase: 0.0,
            pending_activation_ms: None,
            last_av_input_ms: None,
            last_ventricular_ms: None,
            escape_reference_ms: 0.0,
        })
    }

    pub fn parameters(&self) -> PacingParameters {
        self.parameters
    }
    pub fn output(&self) -> CardiacModelOutput {
        self.output
    }

    /// Changing pacing clears pending conduction and restarts pacemaker timing.
    pub fn set_parameters(&mut self, parameters: PacingParameters) -> Result<(), InputError> {
        parameters.validate()?;
        self.parameters = parameters;
        self.sa_phase = 0.0;
        self.pending_activation_ms = None;
        self.last_av_input_ms = None;
        self.escape_reference_ms = self.output.elapsed.as_secs_f64() * 1_000.0;
        Ok(())
    }

    /// Advance exactly one millisecond. Errors leave the model unchanged.
    pub fn advance(&mut self, controls: CardiacControls) -> Result<CardiacModelOutput, InputError> {
        controls.validate()?;
        let next =
            crate::physiology::coupling::next_time(self.output.elapsed, Duration::from_millis(1))?;
        let mut candidate = self.clone();
        candidate.step(next, controls)?;
        *self = candidate;
        Ok(self.output)
    }

    fn step(&mut self, next: Duration, controls: CardiacControls) -> Result<(), InputError> {
        let start_ms = self.output.elapsed.as_secs_f64() * 1_000.0;
        let end_ms = next.as_secs_f64() * 1_000.0;
        if end_ms <= start_ms {
            return Err(InputError {
                field: "pacing_time_precision",
            });
        }
        self.output.atrial_activation = false;
        self.output.ventricular_activation = false;
        self.output.ventricular_source = None;
        let rate = self.parameters.sa_rate_bpm
            * (1.0 + self.parameters.sympathetic_gain * controls.sympathetic
                - self.parameters.parasympathetic_gain * controls.parasympathetic);
        nonnegative("effective_sa_rate_bpm", rate)?;
        let increment = rate / 60_000.0;
        let phase = self.sa_phase + increment;
        if phase >= 1.0 {
            let atrial_time = start_ms + (1.0 - self.sa_phase) / increment;
            self.sa_phase = phase - 1.0;
            self.output.atrial_activations =
                self.output
                    .atrial_activations
                    .checked_add(1)
                    .ok_or(InputError {
                        field: "atrial_activations",
                    })?;
            self.output.atrial_activation = true;
            let eligible = self
                .last_av_input_ms
                .is_none_or(|last| atrial_time - last >= self.parameters.av_refractory_ms);
            if self.parameters.av_conduction_enabled
                && eligible
                && self.pending_activation_ms.is_none()
            {
                self.last_av_input_ms = Some(atrial_time);
                self.escape_reference_ms = atrial_time;
                self.pending_activation_ms = Some(atrial_time + self.parameters.av_delay_ms);
            }
        } else {
            self.sa_phase = phase;
        }

        let escape_time = if self.parameters.av_escape_rate_bpm > 0.0 {
            Some(self.escape_reference_ms + 60_000.0 / self.parameters.av_escape_rate_bpm)
        } else {
            None
        };
        let activation = self.pending_activation_ms.or(escape_time);
        if let Some(time) = activation.filter(|time| *time <= end_ms) {
            if time < start_ms {
                return Err(InputError {
                    field: "pacing_event_time",
                });
            }
            self.output.ventricular_activations = self
                .output
                .ventricular_activations
                .checked_add(1)
                .ok_or(InputError {
                    field: "ventricular_activations",
                })?;
            self.output.ventricular_activation = true;
            self.output.ventricular_source = Some(if self.pending_activation_ms.is_some() {
                VentricularSource::ConductedAtrial
            } else {
                VentricularSource::JunctionalEscape
            });
            if let Some(previous) = self.last_ventricular_ms {
                let interval = time - previous;
                if interval <= 0.0 || !interval.is_finite() {
                    return Err(InputError {
                        field: "ventricular_interval",
                    });
                }
                self.output.last_ventricular_rate_bpm = Some(60_000.0 / interval);
            }
            self.last_ventricular_ms = Some(time);
            self.escape_reference_ms = time;
            self.pending_activation_ms = None;
        }
        self.output.elapsed = next;
        Ok(())
    }
}
