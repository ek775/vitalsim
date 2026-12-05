//! Deterministic educational pacing and conduction patterns, not a diagnostic model.
use std::collections::VecDeque;
use std::time::Duration;

use crate::physiology::{InputError, coupling::fraction, input::nonnegative};

use super::rhythm::irregular;
pub use super::rhythm::{Rhythm, RhythmParseError};

/// Rates are bpm, times are milliseconds, and autonomic gains are dimensionless.
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct PacingParameters {
    /// Selects interval, conduction, ectopy, waveform, and perfusion behavior.
    pub rhythm: Rhythm,
    pub sa_rate_bpm: f64,
    pub av_escape_rate_bpm: f64,
    pub av_conduction_enabled: bool,
    pub av_delay_ms: f64,
    pub av_refractory_ms: f64,
    pub sympathetic_gain: f64,
    pub parasympathetic_gain: f64,
}

impl PacingParameters {
    fn validate(&self) -> Result<(), InputError> {
        nonnegative("sa_rate_bpm", self.sa_rate_bpm)?;
        nonnegative("av_escape_rate_bpm", self.av_escape_rate_bpm)?;
        if self.sa_rate_bpm > 600.0 || self.av_escape_rate_bpm > 300.0 {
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

#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct CardiacControls {
    pub sympathetic: f64,
    pub parasympathetic: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VentricularSource {
    ConductedAtrial,
    JunctionalEscape,
    PrematureJunctional,
    VentricularEscape,
    PrematureVentricular,
    VentricularTachycardia,
    Paced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtrialSource {
    Sinus,
    Ectopic(u8),
    Retrograde,
    Paced,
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
    pub rhythm: Rhythm,
    pub atrial_activations: u64,
    pub ventricular_activations: u64,
    /// True only during the last step.
    pub atrial_activation: bool,
    pub atrial_source: Option<AtrialSource>,
    /// True only during the last step.
    pub ventricular_activation: bool,
    /// Origin of the last step's activation; absent between events.
    pub ventricular_source: Option<VentricularSource>,
    /// Organized electrical activation with effective ejection in this scenario.
    pub effective_ejection: bool,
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
    ectopic: VecDeque<(f64, VentricularSource)>,
    retrograde_ms: Option<f64>,
    av_inputs: u64,
    av_cycle: u8,
    block_group: u64,
    conducted_beats: u64,
    skipped_sinus: u8,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EventKind {
    Conducted,
    Ectopic,
    Automatic,
}

impl CardiacModel {
    pub fn new(parameters: PacingParameters) -> Result<Self, InputError> {
        parameters.validate()?;
        Ok(Self {
            parameters,
            output: CardiacModelOutput {
                elapsed: Duration::ZERO,
                rhythm: parameters.rhythm,
                atrial_activations: 0,
                ventricular_activations: 0,
                atrial_activation: false,
                atrial_source: None,
                ventricular_activation: false,
                ventricular_source: None,
                effective_ejection: false,
                last_ventricular_rate_bpm: None,
            },
            sa_phase: 0.0,
            pending_activation_ms: None,
            last_av_input_ms: None,
            last_ventricular_ms: None,
            escape_reference_ms: 0.0,
            ectopic: VecDeque::new(),
            retrograde_ms: None,
            av_inputs: 0,
            av_cycle: 0,
            block_group: 0,
            conducted_beats: 0,
            skipped_sinus: 0,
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
        self.output.rhythm = parameters.rhythm;
        self.sa_phase = 0.0;
        self.pending_activation_ms = None;
        self.last_av_input_ms = None;
        self.escape_reference_ms = self.output.elapsed.as_secs_f64() * 1_000.0;
        self.ectopic.clear();
        self.retrograde_ms = None;
        self.av_inputs = 0;
        self.av_cycle = 0;
        self.block_group = 0;
        self.conducted_beats = 0;
        self.skipped_sinus = 0;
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
        self.output.atrial_source = None;
        self.output.ventricular_activation = false;
        self.output.ventricular_source = None;
        self.output.effective_ejection = false;
        let rate = self.parameters.sa_rate_bpm
            * (1.0 + self.parameters.sympathetic_gain * controls.sympathetic
                - self.parameters.parasympathetic_gain * controls.parasympathetic);
        nonnegative("effective_sa_rate_bpm", rate)?;
        let increment = rate / 60_000.0;
        let phase = self.sa_phase + increment;
        let target = self.atrial_interval_factor();
        if phase >= target {
            let atrial_time = start_ms + (target - self.sa_phase) / increment;
            self.sa_phase = phase - target;
            self.emit_atrial(self.atrial_source())?;
            self.conduct_atrial(atrial_time)?;
        } else {
            self.sa_phase = phase;
        }

        while let Some((time, mut source, kind)) =
            self.next_event().filter(|event| event.0 <= end_ms)
        {
            if time < start_ms {
                return Err(InputError {
                    field: "pacing_event_time",
                });
            }
            match kind {
                EventKind::Conducted => self.pending_activation_ms = None,
                EventKind::Ectopic => {
                    self.ectopic.pop_front();
                }
                EventKind::Automatic => self.escape_reference_ms = time,
            }
            if self
                .last_ventricular_ms
                .is_none_or(|last| time - last >= 150.0)
            {
                if source == VentricularSource::ConductedAtrial
                    && self.parameters.rhythm == Rhythm::DualChamberPaced
                {
                    source = VentricularSource::Paced;
                }
                self.emit_ventricular(time, source)?;
                if kind == EventKind::Conducted {
                    self.schedule_ectopy(time)?;
                }
                let retrograde_delay = match self.parameters.rhythm {
                    Rhythm::AvNodalReentrantTachycardia => Some(20.0),
                    Rhythm::AvReentrantTachycardia => Some(100.0),
                    _ => None,
                };
                if let Some(delay) = retrograde_delay {
                    self.retrograde_ms = Some(time + delay);
                }
            }
        }
        if self.retrograde_ms.is_some_and(|time| time <= end_ms) {
            self.emit_atrial(AtrialSource::Retrograde)?;
            self.retrograde_ms = None;
        }
        self.output.elapsed = next;
        Ok(())
    }

    fn next_event(&self) -> Option<(f64, VentricularSource, EventKind)> {
        let mut event = self.pending_activation_ms.map(|time| {
            (
                time,
                VentricularSource::ConductedAtrial,
                EventKind::Conducted,
            )
        });
        if let Some((time, source)) = self.ectopic.front().copied()
            && event.is_none_or(|event| time < event.0)
        {
            event = Some((time, source, EventKind::Ectopic));
        }
        if self.parameters.av_escape_rate_bpm > 0.0 {
            let variation = if self.parameters.rhythm.is_af() {
                0.6 + 0.8 * irregular(self.output.ventricular_activations)
            } else if self.parameters.rhythm == Rhythm::PolymorphicVentricularTachycardia {
                0.9 + 0.2 * irregular(self.output.ventricular_activations)
            } else {
                1.0
            };
            let time = self.escape_reference_ms
                + variation * 60_000.0 / self.parameters.av_escape_rate_bpm;
            if event.is_none_or(|event| time < event.0) {
                event = Some((time, self.escape_source(), EventKind::Automatic));
            }
        }
        event
    }

    fn emit_atrial(&mut self, source: AtrialSource) -> Result<(), InputError> {
        // Coincident sinus/retrograde impulses form one resolved atrial event.
        if self.output.atrial_activation {
            return Ok(());
        }
        self.output.atrial_activations =
            increment("atrial_activations", self.output.atrial_activations)?;
        self.output.atrial_activation = true;
        self.output.atrial_source = Some(source);
        Ok(())
    }

    fn emit_ventricular(&mut self, time: f64, source: VentricularSource) -> Result<(), InputError> {
        self.output.ventricular_activations = increment(
            "ventricular_activations",
            self.output.ventricular_activations,
        )?;
        self.output.ventricular_activation = true;
        self.output.ventricular_source = Some(source);
        self.output.effective_ejection = self.parameters.rhythm.perfusing();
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
        Ok(())
    }

    fn atrial_interval_factor(&self) -> f64 {
        let index = self.output.atrial_activations;
        match self.parameters.rhythm {
            Rhythm::SinusArrhythmia => 1.0 + 0.18 * (index as f64 * 0.9).sin(),
            Rhythm::SinusPause if index % 5 == 4 => 2.5,
            Rhythm::SinoatrialExitBlock if index % 5 == 4 => 2.0,
            Rhythm::PrematureAtrialContractions | Rhythm::BlockedPrematureAtrialContractions
                if index % 5 == 4 =>
            {
                0.55
            }
            Rhythm::WanderingAtrialPacemaker | Rhythm::MultifocalAtrialTachycardia => {
                0.8 + 0.4 * irregular(index)
            }
            _ => 1.0,
        }
    }

    fn atrial_source(&self) -> AtrialSource {
        match self.parameters.rhythm {
            Rhythm::AtrialPaced | Rhythm::DualChamberPaced => AtrialSource::Paced,
            Rhythm::AtrialEscape | Rhythm::EctopicAtrialRhythm | Rhythm::AtrialTachycardia => {
                AtrialSource::Ectopic(1)
            }
            Rhythm::WanderingAtrialPacemaker | Rhythm::MultifocalAtrialTachycardia => {
                AtrialSource::Ectopic((self.output.atrial_activations % 3 + 1) as u8)
            }
            Rhythm::PrematureAtrialContractions | Rhythm::BlockedPrematureAtrialContractions
                if self.output.atrial_activations % 5 == 4 =>
            {
                AtrialSource::Ectopic(1)
            }
            _ => AtrialSource::Sinus,
        }
    }

    fn conduct_atrial(&mut self, time: f64) -> Result<(), InputError> {
        if !self.parameters.av_conduction_enabled
            || self.pending_activation_ms.is_some()
            || self
                .last_av_input_ms
                .is_some_and(|last| time - last < self.parameters.av_refractory_ms)
        {
            return Ok(());
        }
        if self.skipped_sinus > 0 {
            self.skipped_sinus -= 1;
            return Ok(());
        }
        if self.parameters.rhythm == Rhythm::BlockedPrematureAtrialContractions
            && self.output.atrial_activations.is_multiple_of(5)
        {
            return Ok(());
        }
        let index = self.av_inputs;
        self.av_inputs = increment("av_inputs", self.av_inputs)?;
        let mut delay = self.parameters.av_delay_ms;
        let conduct = match self.parameters.rhythm {
            Rhythm::MobitzI => {
                let phase = index % 4;
                delay += [0.0, 80.0, 120.0, 0.0][phase as usize];
                phase != 3
            }
            Rhythm::MobitzII => index % 3 != 2,
            Rhythm::AvBlock2To1 | Rhythm::AtrialFlutter => (index + 1).is_multiple_of(2),
            Rhythm::AtrialFlutter3To1 => (index + 1).is_multiple_of(3),
            Rhythm::HighGradeAvBlock | Rhythm::AtrialFlutter4To1 => (index + 1).is_multiple_of(4),
            Rhythm::AtrialFlutterVariableBlock => {
                self.av_cycle += 1;
                let ratio = [2, 3, 4, 2, 4, 3][(self.block_group % 6) as usize];
                if self.av_cycle == ratio {
                    self.av_cycle = 0;
                    self.block_group = increment("av_block_groups", self.block_group)?;
                    true
                } else {
                    false
                }
            }
            _ => true,
        };
        if conduct {
            self.last_av_input_ms = Some(time);
            self.escape_reference_ms = time;
            self.pending_activation_ms = Some(time + delay);
        }
        Ok(())
    }

    fn escape_source(&self) -> VentricularSource {
        match self.parameters.rhythm {
            Rhythm::Idioventricular
            | Rhythm::AcceleratedIdioventricular
            | Rhythm::CompleteAvBlockVentricularEscape => VentricularSource::VentricularEscape,
            Rhythm::VentricularTachycardia
            | Rhythm::PulselessVentricularTachycardia
            | Rhythm::PolymorphicVentricularTachycardia
            | Rhythm::TorsadesDePointes
            | Rhythm::VentricularFlutter => VentricularSource::VentricularTachycardia,
            Rhythm::VentricularPaced => VentricularSource::Paced,
            rhythm if rhythm.is_af() => VentricularSource::ConductedAtrial,
            _ => VentricularSource::JunctionalEscape,
        }
    }

    fn schedule_ectopy(&mut self, time: f64) -> Result<(), InputError> {
        self.conducted_beats = increment("conducted_beats", self.conducted_beats)?;
        let (every, burst, source) = match self.parameters.rhythm {
            Rhythm::PrematureJunctionalContractions => {
                (4, 1, VentricularSource::PrematureJunctional)
            }
            Rhythm::PrematureVentricularContractions => {
                (4, 1, VentricularSource::PrematureVentricular)
            }
            Rhythm::VentricularBigeminy => (1, 1, VentricularSource::PrematureVentricular),
            Rhythm::VentricularTrigeminy => (2, 1, VentricularSource::PrematureVentricular),
            Rhythm::VentricularCouplets => (4, 2, VentricularSource::PrematureVentricular),
            Rhythm::VentricularTriplets => (4, 3, VentricularSource::PrematureVentricular),
            Rhythm::NonsustainedVentricularTachycardia => {
                (4, 5, VentricularSource::VentricularTachycardia)
            }
            _ => return Ok(()),
        };
        if self.conducted_beats.is_multiple_of(every) {
            for beat in 0..burst {
                let event_time = time + 350.0 + f64::from(beat) * 220.0;
                let index = self.ectopic.partition_point(|event| event.0 <= event_time);
                self.ectopic.insert(index, (event_time, source));
            }
            self.skipped_sinus = 1;
        }
        Ok(())
    }
}

fn increment(field: &'static str, value: u64) -> Result<u64, InputError> {
    value.checked_add(1).ok_or(InputError { field })
}
