//! Activation-arrival myocardial strands and membrane-gradient ECG sources.
//!
//! This is not a bidomain/ionic model or a clinically validated ECG generator.
use std::{collections::VecDeque, sync::Arc, time::Duration};

use crate::physiology::{InputError, coupling::next_time, input::nonnegative};

use super::{
    ecg::{
        CurrentDipole, EcgSample, SourceProjection, TorsoModel, difference, finite, norm,
        positive,
    },
    model::{AtrialSource, CardiacModelOutput, VentricularSource},
    rhythm::{Rhythm, irregular},
};
use crate::physiology::stochastic::{RandomSeed, RandomSource, RandomStream};

use super::artifact::{EcgArtifactModel, EcgArtifactParameters};

/// Spatial samples resolving the short upstroke, with a dipole per adjacent pair.
///
/// The resolution sets both staircase granularity of propagating activation and
/// fidelity of regional gradients: doubling the number of segments halves the
/// spacing between adjacent dipoles and doubles their count, approximating the
/// wavefront far more faithfully. Each strand's conduction-transit time is
/// distributed over the finer grid without change.
pub const STRAND_SITES: usize = 129;
/// Engineering limits for user-supplied geometry and pending activation history.
pub const MAX_STRANDS: usize = 128;
pub const MAX_PENDING_WAVES_PER_STRAND: usize = 64;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
#[repr(usize)]
pub enum ActivationTrigger {
    Atrial,
    Ventricular,
}

/// A lumped myocardial bundle; propagation follows distance / velocity.
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct MyocardialStrand {
    pub trigger: ActivationTrigger,
    pub start_m: [f64; 3],
    pub end_m: [f64; 3],
    /// Arrival at the start relative to the corresponding pacing event.
    pub activation_delay_ms: f64,
    pub conduction_velocity_m_s: f64,
    /// Peak effective bundle area; recruitment tapers smoothly to zero at either end.
    pub cross_section_m2: f64,
    pub intracellular_conductivity_s_m: f64,
    pub action_potential_amplitude_mv: f64,
    /// Distal minus proximal resting voltage, relative to healthy tissue (mV).
    #[serde(default)]
    pub resting_potential_gradient_mv: f64,
    /// Distal minus proximal AP excursion (mV); creates a regional plateau gradient.
    #[serde(default)]
    pub action_potential_amplitude_gradient_mv: f64,
    pub upstroke_ms: f64,
    /// Duration to full recovery at each end, interpolated along the strand.
    pub proximal_apd_ms: f64,
    pub distal_apd_ms: f64,
    pub repolarization_ms: f64,
}

impl MyocardialStrand {
    fn transit_ms(self) -> f64 {
        1_000.0 * norm(difference(self.end_m, self.start_m)) / self.conduction_velocity_m_s
    }

    fn apd_ms(self, site: usize) -> f64 {
        let fraction = site as f64 / (STRAND_SITES - 1) as f64;
        self.proximal_apd_ms + fraction * (self.distal_apd_ms - self.proximal_apd_ms)
    }

    fn arrival_delay(self, site: usize) -> Result<Duration, InputError> {
        let ms =
            self.activation_delay_ms + self.transit_ms() * site as f64 / (STRAND_SITES - 1) as f64;
        Duration::try_from_secs_f64(ms / 1_000.0).map_err(|_| InputError {
            field: "ecg_activation_delay_ms",
        })
    }

    fn validate(self) -> Result<(), InputError> {
        finite("ecg_strand_position_m", &self.start_m)?;
        finite("ecg_strand_position_m", &self.end_m)?;
        positive(
            "ecg_strand_length_m",
            norm(difference(self.end_m, self.start_m)),
        )?;
        nonnegative("ecg_activation_delay_ms", self.activation_delay_ms)?;
        positive("ecg_conduction_velocity_m_s", self.conduction_velocity_m_s)?;
        positive("ecg_cross_section_m2", self.cross_section_m2)?;
        positive(
            "ecg_intracellular_conductivity_s_m",
            self.intracellular_conductivity_s_m,
        )?;
        positive(
            "ecg_action_potential_amplitude_mv",
            self.action_potential_amplitude_mv,
        )?;
        finite(
            "ecg_resting_potential_gradient_mv",
            &[self.resting_potential_gradient_mv],
        )?;
        finite(
            "ecg_action_potential_amplitude_gradient_mv",
            &[self.action_potential_amplitude_gradient_mv],
        )?;
        positive(
            "ecg_distal_action_potential_amplitude_mv",
            self.action_potential_amplitude_mv + self.action_potential_amplitude_gradient_mv,
        )?;
        positive("ecg_upstroke_ms", self.upstroke_ms)?;
        positive("ecg_repolarization_ms", self.repolarization_ms)?;
        positive("ecg_proximal_apd_ms", self.proximal_apd_ms)?;
        positive("ecg_distal_apd_ms", self.distal_apd_ms)?;
        if self.upstroke_ms + self.repolarization_ms >= self.proximal_apd_ms.min(self.distal_apd_ms)
        {
            return Err(InputError {
                field: "ecg_apd_ms",
            });
        }
        // Bound pending conduction history for this reduced-order model.
        if self.activation_delay_ms + self.transit_ms() > 1_000.0 {
            return Err(InputError {
                field: "ecg_transit_ms",
            });
        }
        self.arrival_delay(STRAND_SITES - 1)?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EcgModelParameters {
    pub torso: TorsoModel,
    pub strands: Vec<MyocardialStrand>,
}

impl Default for EcgModelParameters {
    fn default() -> Self {
        use ActivationTrigger::{Atrial, Ventricular};
        let strand = |trigger, start_m, end_m, activation_delay_ms, cross_section_m2| {
            let atrial = trigger == Atrial;
            let transit_ms = 1_000.0 * norm(difference(end_m, start_m)) / 0.8;
            let center = std::array::from_fn::<_, 3, _>(|axis| (start_m[axis] + end_m[axis]) / 2.0);
            // Coordinate regional recovery centers and include conduction time in APD.
            // The common gradient sets a left/inferior/anterior recovery orientation.
            let recovery_ms = |position: [f64; 3]| {
                340.0
                    - 1_100.0 * (position[0] - center[0])
                    - 500.0 * (position[1] - center[1])
                    - 2_200.0 * (position[2] - center[2])
            };
            MyocardialStrand {
                trigger,
                start_m,
                end_m,
                activation_delay_ms,
                conduction_velocity_m_s: 0.8,
                cross_section_m2,
                intracellular_conductivity_s_m: 0.2,
                action_potential_amplitude_mv: 110.0,
                resting_potential_gradient_mv: 0.0,
                action_potential_amplitude_gradient_mv: 0.0,
                upstroke_ms: 2.0,
                // Nearly synchronous atrial recovery keeps Ta small and within QRS.
                proximal_apd_ms: (if atrial { 230.0 } else { recovery_ms(start_m) })
                    - activation_delay_ms,
                distal_apd_ms: if atrial {
                    240.0 - activation_delay_ms - transit_ms
                } else {
                    recovery_ms(end_m) - activation_delay_ms - transit_ms
                },
                repolarization_ms: if atrial { 70.0 } else { 100.0 },
            }
        };
        Self {
            torso: TorsoModel::default(),
            // RA, LA; septum, apical LV, lateral LV, RV, posterior LV, basal LV.
            // Effective cross sections are calibrated so normal-sinus median-beat
            // P/QRS/T amplitudes land inside the 0.8-3.2 mV limb and comparable
            // chest ranges measured from real MIT-BIH median beats (see
            // references/REAL_REFERENCE_TARGETS.md); they remain illustrative.
            strands: vec![
                strand(
                    Atrial,
                    [-0.025, -0.045, 0.01],
                    [-0.01, -0.005, 0.015],
                    0.0,
                    0.00027,
                ),
                strand(
                    Atrial,
                    [-0.005, -0.04, -0.01],
                    [0.035, -0.015, -0.02],
                    20.0,
                    0.00027,
                ),
                strand(
                    Ventricular,
                    [0.02, 0.0, 0.0],
                    [0.008, 0.006, 0.008],
                    0.0,
                    0.00045,
                ),
                strand(
                    Ventricular,
                    [0.025, 0.015, 0.0],
                    [0.055, 0.055, 0.005],
                    10.0,
                    0.00117,
                ),
                strand(
                    Ventricular,
                    [0.03, 0.005, 0.0],
                    [0.065, 0.015, -0.01],
                    15.0,
                    0.00162,
                ),
                strand(
                    Ventricular,
                    [0.005, 0.005, 0.01],
                    [-0.02, 0.025, 0.04],
                    8.0,
                    0.00054,
                ),
                strand(
                    Ventricular,
                    [0.04, 0.005, 0.0],
                    [0.055, 0.01, -0.035],
                    25.0,
                    0.0009,
                ),
                strand(
                    Ventricular,
                    [0.035, 0.0, 0.0],
                    [0.025, -0.025, -0.015],
                    50.0,
                    0.00045,
                ),
            ],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct EcgModel {
    parameters: EcgModelParameters,
    last_activation: Vec<[Option<Duration>; STRAND_SITES]>,
    site_shapes: Vec<[ActivationShape; STRAND_SITES]>,
    pending: Vec<VecDeque<Wavefront>>,
    regional_next: Vec<Duration>,
    regional_counts: Vec<u64>,
    rhythm: Rhythm,
    sources: Vec<CurrentDipole>,
    projection: Arc<[SourceProjection]>,
    output: EcgSample,
    /// Opt-in sensor artifacts; `None` keeps every published voltage raw.
    artifact: Option<(EcgArtifactModel, RandomSource)>,
    artifact_seed: RandomSeed,
}

#[derive(Debug, Clone, PartialEq)]
struct Wavefront {
    started: Duration,
    next_site: usize,
    shape: ActivationShape,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct ActivationShape {
    speed: f64,
    amplitude: f64,
    apd: f64,
    reverse: bool,
    extra_delay_ms: f64,
}

impl Default for ActivationShape {
    fn default() -> Self {
        Self {
            speed: 1.0,
            amplitude: 1.0,
            apd: 1.0,
            reverse: false,
            extra_delay_ms: 0.0,
        }
    }
}

#[derive(Clone, Copy)]
struct WaveformDrive {
    rhythm: Rhythm,
    atrial: Option<AtrialSource>,
    ventricular: Option<VentricularSource>,
    ventricular_index: u64,
    rate_bpm: Option<f64>,
}

impl EcgModel {
    pub fn new(parameters: EcgModelParameters) -> Result<Self, InputError> {
        if parameters.strands.is_empty() || parameters.strands.len() > MAX_STRANDS {
            return Err(InputError {
                field: "ecg_strands",
            });
        }
        parameters.torso.validate()?;
        for strand in &parameters.strands {
            strand.validate()?;
        }
        let last_activation = vec![[None; STRAND_SITES]; parameters.strands.len()];
        let pending = vec![VecDeque::new(); parameters.strands.len()];
        let site_shapes =
            vec![[ActivationShape::default(); STRAND_SITES]; parameters.strands.len()];
        let regional_next = vec![Duration::ZERO; parameters.strands.len()];
        let regional_counts = vec![0; parameters.strands.len()];
        let mut model = Self {
            parameters,
            last_activation,
            site_shapes,
            pending,
            regional_next,
            regional_counts,
            rhythm: Rhythm::NormalSinus,
            sources: Vec::new(),
            projection: Arc::from([]),
            output: EcgSample::from_electrodes(Duration::ZERO, [0.0; 10])?,
            artifact: None,
            artifact_seed: RandomSeed(0),
        };
        model.update_sources(Duration::ZERO)?;
        model.projection = model.project_sources(model.parameters.torso)?;
        model.output = model.capture(Duration::ZERO)?;
        Ok(model)
    }

    pub fn parameters(&self) -> &EcgModelParameters {
        &self.parameters
    }

    /// Enable or reseed sensor artifacts without touching physiology or time.
    ///
    /// Artifacts draw exclusively from the dedicated `SensorArtifacts` stream,
    /// so enabling them cannot change pacing, circulation, or gas exchange;
    /// disabling them returns to raw published voltages. Re-enabling with a
    /// new seed restarts only the artifact process.
    pub fn set_artifacts(
        &mut self,
        seed: RandomSeed,
        parameters: EcgArtifactParameters,
    ) -> Result<(), InputError> {
        let model = EcgArtifactModel::new(parameters)?;
        self.artifact = Some((model, seed.stream(RandomStream::SensorArtifacts)));
        self.artifact_seed = seed;
        tracing::info!(?parameters, "ECG sensor artifacts enabled");
        Ok(())
    }

    pub fn disable_artifacts(&mut self) {
        self.artifact = None;
        tracing::info!("ECG sensor artifacts disabled");
    }

    pub fn artifacts_enabled(&self) -> bool {
        self.artifact.is_some()
    }

    /// Current artifact configuration, if enabled.
    pub fn artifact_configuration(&self) -> Option<(RandomSeed, EcgArtifactParameters)> {
        self.artifact
            .as_ref()
            .map(|(model, _)| (self.artifact_seed, model.parameters()))
    }

    pub fn output(&self) -> EcgSample {
        self.output
    }

    pub fn sources(&self) -> &[CurrentDipole] {
        &self.sources
    }

    /// Most recent accepted activation per strand/site; None before the first.
    pub fn last_activations(&self) -> &[[Option<Duration>; STRAND_SITES]] {
        &self.last_activation
    }

    /// Reposition electrodes/recompute capture without restarting tissue state.
    pub fn set_torso(&mut self, torso: TorsoModel) -> Result<(), InputError> {
        let output = torso.capture(self.output.elapsed, &self.sources)?;
        let projection = self.project_sources(torso)?;
        self.parameters.torso = torso;
        self.projection = projection;
        self.output = output;
        Ok(())
    }

    fn project_sources(&self, torso: TorsoModel) -> Result<Arc<[SourceProjection]>, InputError> {
        self.sources
            .iter()
            .take(self.parameters.strands.len() * (STRAND_SITES - 1))
            .map(|source| torso.source_projection(source.position_m))
            .collect::<Result<_, _>>()
    }

    fn capture(&self, elapsed: Duration) -> Result<EcgSample, InputError> {
        let mut potentials = [0.0; 10];
        for (source, projection) in self.sources.iter().zip(self.projection.iter()) {
            projection.accumulate(source.moment_a_m, &mut potentials);
        }
        // Pacing stimuli are transient extra sources, not fixed myocardial segments.
        for source in &self.sources[self.projection.len()..] {
            self.parameters
                .torso
                .source_projection(source.position_m)?
                .accumulate(source.moment_a_m, &mut potentials);
        }
        EcgSample::from_electrodes(elapsed, potentials)
    }

    /// Advance exactly 1 ms; trigger timestamps are quantized to this boundary.
    /// A recovering site ignores arriving stimuli until its AP has completed.
    pub fn advance(
        &mut self,
        atrial_activation: bool,
        ventricular_activation: bool,
    ) -> Result<EcgSample, InputError> {
        self.advance_drive(WaveformDrive {
            rhythm: Rhythm::NormalSinus,
            atrial: atrial_activation.then_some(AtrialSource::Sinus),
            ventricular: ventricular_activation.then_some(VentricularSource::ConductedAtrial),
            ventricular_index: 0,
            rate_bpm: None,
        })
    }

    /// Apply rhythm-specific regional activation, morphology, and pacing stimuli.
    pub fn advance_cardiac(
        &mut self,
        cardiac: CardiacModelOutput,
    ) -> Result<EcgSample, InputError> {
        let drive = self.cardiac_drive(cardiac)?;
        self.advance_drive(drive)
    }

    pub(crate) fn advance_cardiac_in_place(
        &mut self,
        cardiac: CardiacModelOutput,
    ) -> Result<(), InputError> {
        let drive = self.cardiac_drive(cardiac)?;
        self.step(drive)
    }

    fn cardiac_drive(&self, cardiac: CardiacModelOutput) -> Result<WaveformDrive, InputError> {
        if cardiac.elapsed != next_time(self.output.elapsed, Duration::from_millis(1))?
            || cardiac.atrial_activation != cardiac.atrial_source.is_some()
            || cardiac.ventricular_activation != cardiac.ventricular_source.is_some()
        {
            return Err(InputError {
                field: "ecg_pacing_events",
            });
        }
        if let Some(rate) = cardiac.last_ventricular_rate_bpm {
            positive("ecg_ventricular_rate_bpm", rate)?;
        }
        Ok(WaveformDrive {
            rhythm: cardiac.rhythm,
            atrial: cardiac.atrial_source,
            ventricular: cardiac.ventricular_source,
            ventricular_index: cardiac.ventricular_activations,
            rate_bpm: cardiac.last_ventricular_rate_bpm,
        })
    }

    fn advance_drive(&mut self, drive: WaveformDrive) -> Result<EcgSample, InputError> {
        let mut candidate = self.clone();
        candidate.step(drive)?;
        *self = candidate;
        Ok(self.output)
    }

    fn step(&mut self, drive: WaveformDrive) -> Result<(), InputError> {
        let now = next_time(self.output.elapsed, Duration::from_millis(1))?;
        if let Some((artifact, random)) = &mut self.artifact {
            artifact.advance(random)?;
        }
        if drive.rhythm != self.rhythm {
            for (index, next) in self.regional_next.iter_mut().enumerate() {
                *next = now
                    .checked_add(Duration::from_millis((index as u64 % 8) * 17))
                    .ok_or(InputError {
                        field: "ecg_regional_time",
                    })?;
            }
            self.regional_counts.fill(0);
            self.rhythm = drive.rhythm;
        }
        for (index, (((strand, activations), shapes), queue)) in self
            .parameters
            .strands
            .iter()
            .zip(&mut self.last_activation)
            .zip(&mut self.site_shapes)
            .zip(&mut self.pending)
            .enumerate()
        {
            let regional = (drive.rhythm.is_af() && strand.trigger == ActivationTrigger::Atrial)
                || (drive.rhythm.is_vf() && strand.trigger == ActivationTrigger::Ventricular);
            let trigger = if regional {
                if now >= self.regional_next[index] {
                    let count = self.regional_counts[index];
                    let variation = irregular(count.wrapping_add((index as u64).wrapping_mul(131)));
                    let interval_ms = if strand.trigger == ActivationTrigger::Atrial {
                        125.0 + 75.0 * variation
                    } else {
                        145.0 + 85.0 * variation
                    };
                    self.regional_next[index] = now
                        .checked_add(Duration::from_secs_f64(interval_ms / 1_000.0))
                        .ok_or(InputError {
                            field: "ecg_regional_time",
                        })?;
                    self.regional_counts[index] = count.checked_add(1).ok_or(InputError {
                        field: "ecg_regional_activations",
                    })?;
                    true
                } else {
                    false
                }
            } else {
                match strand.trigger {
                    ActivationTrigger::Atrial => drive.atrial.is_some(),
                    ActivationTrigger::Ventricular => drive.ventricular.is_some(),
                }
            };
            if trigger {
                if queue.len() >= MAX_PENDING_WAVES_PER_STRAND {
                    return Err(InputError {
                        field: "ecg_pending_wavefronts",
                    });
                }
                queue.push_back(Wavefront {
                    started: now,
                    next_site: 0,
                    shape: activation_shape(
                        *strand,
                        index,
                        drive,
                        regional,
                        self.regional_counts[index],
                    ),
                });
            }
            for wave in queue.iter_mut() {
                while wave.next_site < STRAND_SITES {
                    let site = if wave.shape.reverse {
                        STRAND_SITES - 1 - wave.next_site
                    } else {
                        wave.next_site
                    };
                    let delay_ms = strand.activation_delay_ms
                        + wave.shape.extra_delay_ms
                        + strand.transit_ms() / wave.shape.speed * wave.next_site as f64
                            / (STRAND_SITES - 1) as f64;
                    let delay = Duration::try_from_secs_f64(delay_ms / 1_000.0).map_err(|_| {
                        InputError {
                            field: "ecg_wavefront_delay_ms",
                        }
                    })?;
                    let arrival = wave.started.checked_add(delay).ok_or(InputError {
                        field: "ecg_activation_time",
                    })?;
                    if arrival > now {
                        break;
                    }
                    let last = &mut activations[site];
                    if !last.is_none_or(|last| {
                        arrival.saturating_sub(last).as_secs_f64() * 1_000.0
                            >= strand.apd_ms(site) * shapes[site].apd
                    }) {
                        // A blocked wave cannot stimulate recovered sites downstream.
                        wave.next_site = STRAND_SITES;
                        break;
                    }
                    *last = Some(arrival);
                    shapes[site] = wave.shape;
                    wave.next_site += 1;
                }
            }
            queue.retain(|wave| wave.next_site < STRAND_SITES);
        }
        self.update_sources(now)?;
        for (paced, position_m) in [
            (
                drive.atrial == Some(AtrialSource::Paced),
                [-0.015, -0.035, 0.01],
            ),
            (
                drive.ventricular == Some(VentricularSource::Paced),
                [0.005, 0.04, 0.01],
            ),
        ] {
            if paced {
                self.sources.push(CurrentDipole {
                    position_m,
                    moment_a_m: [0.0, 0.0, 0.00003],
                });
            }
        }
        self.output = self.capture(now)?;
        if let Some((artifact, random)) = &mut self.artifact {
            self.output = artifact.apply(random, &self.output)?;
        }
        Ok(())
    }

    fn update_sources(&mut self, now: Duration) -> Result<(), InputError> {
        self.sources.clear();
        for ((strand, activations), shapes) in self
            .parameters
            .strands
            .iter()
            .zip(&self.last_activation)
            .zip(&self.site_shapes)
        {
            let displacement = difference(strand.end_m, strand.start_m);
            let length = norm(displacement);
            let direction = displacement.map(|value| value / length);
            let voltages: [f64; STRAND_SITES] = std::array::from_fn(|site| {
                let fraction = site as f64 / (STRAND_SITES - 1) as f64;
                let resting = strand.resting_potential_gradient_mv * fraction;
                let Some(activation) = activations[site] else {
                    return resting;
                };
                let age_ms = now.saturating_sub(activation).as_secs_f64() * 1_000.0;
                let shape = shapes[site];
                let rise = smooth_step(age_ms / (strand.upstroke_ms * shape.apd));
                let recovery_start = (strand.apd_ms(site) - strand.repolarization_ms) * shape.apd;
                let recovery =
                    smooth_step((age_ms - recovery_start) / (strand.repolarization_ms * shape.apd));
                let amplitude = strand.action_potential_amplitude_mv
                    + strand.action_potential_amplitude_gradient_mv * fraction;
                resting + amplitude * shape.amplitude * rise * (1.0 - recovery)
            });
            for (segment, pair) in voltages.windows(2).enumerate() {
                let fraction = (segment as f64 + 0.5) / (STRAND_SITES - 1) as f64;
                let position_m = std::array::from_fn(|axis| {
                    strand.start_m[axis] + fraction * displacement[axis]
                });
                // Integral of -sigma_i * grad(Vm) over the bundle segment.
                let magnitude = strand.intracellular_conductivity_s_m
                    * strand.cross_section_m2
                    * (16.0 * fraction.powi(2) * (1.0 - fraction).powi(2))
                    * (pair[0] - pair[1])
                    / 1_000.0;
                finite("ecg_source_strength_a_m", &[magnitude])?;
                self.sources.push(CurrentDipole {
                    position_m,
                    moment_a_m: direction.map(|component| component * magnitude),
                });
            }
        }
        Ok(())
    }
}

fn activation_shape(
    strand: MyocardialStrand,
    index: usize,
    drive: WaveformDrive,
    regional: bool,
    regional_count: u64,
) -> ActivationShape {
    let mut shape = ActivationShape::default();
    if regional {
        let phase = irregular(regional_count.wrapping_add(index as u64));
        shape.reverse = phase < 0.5;
        shape.speed = 0.8 + phase * 0.5;
        shape.apd = if strand.trigger == ActivationTrigger::Atrial {
            0.5
        } else {
            0.35
        };
        shape.amplitude = if drive.rhythm == Rhythm::FineVentricularFibrillation {
            0.05
        } else {
            0.5
        };
        return shape;
    }
    if strand.trigger == ActivationTrigger::Atrial {
        if drive.rhythm.is_flutter() {
            shape.apd = 0.65;
        }
        let focus = match drive.atrial {
            Some(AtrialSource::Ectopic(focus)) => Some([0.025 * f64::from(focus), -0.015, -0.02]),
            Some(AtrialSource::Retrograde) => Some([0.0, 0.0, 0.0]),
            _ => None,
        };
        if let Some(focus) = focus {
            shape.reverse =
                norm(difference(strand.end_m, focus)) < norm(difference(strand.start_m, focus));
            shape.extra_delay_ms = norm(difference(strand.start_m, focus)) * 200.0;
        }
        return shape;
    }
    let defaults = drive.rhythm.parameters();
    let nominal_rate = if defaults.sa_rate_bpm > 0.0 {
        if drive.rhythm.is_flutter() {
            150.0
        } else {
            defaults.sa_rate_bpm
        }
    } else {
        defaults.av_escape_rate_bpm
    };
    let rate = drive.rate_bpm.unwrap_or(nominal_rate).max(nominal_rate);
    if rate > 150.0 {
        shape.apd =
            (45_000.0 / rate / strand.proximal_apd_ms.max(strand.distal_apd_ms)).clamp(0.25, 1.0);
    }
    if drive.rhythm.is_af() && nominal_rate > 0.0 {
        shape.apd = shape.apd.min(
            (27_000.0 / nominal_rate / strand.proximal_apd_ms.max(strand.distal_apd_ms))
                .clamp(0.25, 1.0),
        );
    }
    let wide = matches!(
        drive.ventricular,
        Some(
            VentricularSource::VentricularEscape
                | VentricularSource::PrematureVentricular
                | VentricularSource::VentricularTachycardia
                | VentricularSource::Paced
        )
    );
    if wide {
        if matches!(
            drive.rhythm,
            Rhythm::VentricularCouplets
                | Rhythm::VentricularTriplets
                | Rhythm::NonsustainedVentricularTachycardia
        ) {
            shape.apd = shape.apd.min(0.45);
        }
        let phase = match drive.rhythm {
            Rhythm::TorsadesDePointes => drive.ventricular_index as f64 * 0.45,
            Rhythm::PolymorphicVentricularTachycardia => {
                irregular(drive.ventricular_index) * std::f64::consts::TAU
            }
            _ => 0.0,
        };
        let focus = if matches!(
            drive.rhythm,
            Rhythm::TorsadesDePointes | Rhythm::PolymorphicVentricularTachycardia
        ) {
            [
                0.025 + 0.055 * phase.cos(),
                0.02 + 0.035 * phase.sin(),
                0.035 * (phase * 0.7).sin(),
            ]
        } else if drive.ventricular == Some(VentricularSource::VentricularTachycardia) {
            [0.07, 0.04, -0.01]
        } else {
            [0.0, 0.045, 0.02]
        };
        let start_distance = norm(difference(strand.start_m, focus));
        let end_distance = norm(difference(strand.end_m, focus));
        shape.reverse = end_distance < start_distance;
        shape.speed = 0.65;
        shape.extra_delay_ms = start_distance.min(end_distance) * 300.0;
        if drive.rhythm == Rhythm::TorsadesDePointes {
            shape.amplitude = 0.2 + 0.8 * (phase * 0.5).sin().abs();
        }
    }
    let center =
        std::array::from_fn::<_, 3, _>(|axis| (strand.start_m[axis] + strand.end_m[axis]) / 2.0);
    match drive.rhythm {
        Rhythm::RightBundleBranchBlock if center[0] <= 0.01 => {
            shape.extra_delay_ms += 65.0;
            shape.speed *= 0.7;
        }
        Rhythm::LeftBundleBranchBlock if center[0] > 0.01 => {
            shape.extra_delay_ms += 55.0;
            shape.speed *= 0.7;
            if center[0] < 0.025 {
                shape.reverse = true;
            }
        }
        Rhythm::LeftAnteriorFascicularBlock if center[0] > 0.025 && center[2] >= 0.0 => {
            shape.extra_delay_ms += 35.0;
            shape.reverse = true;
        }
        Rhythm::LeftPosteriorFascicularBlock if center[0] > 0.025 && center[2] < 0.0 => {
            shape.extra_delay_ms += 35.0;
            shape.reverse = true;
        }
        Rhythm::WolffParkinsonWhite => {
            if center[0] > 0.025 && center[1] < 0.0 {
                shape.extra_delay_ms = -strand.activation_delay_ms;
                shape.speed = 0.6;
            } else {
                shape.extra_delay_ms += 60.0;
            }
        }
        _ => {}
    }
    shape
}

fn smooth_step(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}
