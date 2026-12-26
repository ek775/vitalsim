use std::{collections::VecDeque, time::Duration};

use uom::si::ratio::percent;

use crate::physiology::{
    InputError, Patient, PatientOutput, scenarios, stochastic::RandomSeed,
    variability::PatientVariabilityParameters,
};

use super::{
    capture::EcgCapture,
    instruments::{Capnograph, NibpCuff},
};
pub const HISTORY_SAMPLES: usize = 12_000;
pub const MAX_FRAME_ADVANCE: Duration = Duration::from_millis(100);
const PRECONDITION_STEPS: usize = 30_000;

#[derive(Debug, Clone, Copy)]
pub struct WaveSample {
    pub elapsed: Duration,
    pub ecg_mv: [f64; 12],
    pub expired_co2_mmhg: f64,
    /// Instantaneous mouth airflow in L/s (positive = inspiration).
    pub airflow_l_s: f64,
}

/// Fixed retention, including all twelve leads, so changing leads needs no replay.
#[derive(Clone)]
pub struct WaveHistory {
    samples: VecDeque<WaveSample>,
}

impl WaveHistory {
    fn new() -> Self {
        Self {
            samples: VecDeque::with_capacity(HISTORY_SAMPLES),
        }
    }

    fn push(&mut self, sample: WaveSample) {
        if self.samples.len() == HISTORY_SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
    }

    pub fn samples(&self) -> impl DoubleEndedIterator<Item = &WaveSample> + ExactSizeIterator {
        self.samples.iter()
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Vitals {
    pub heart_rate_bpm: Option<f64>,
    pub saturation_percent: Option<f64>,
    pub blood_pressure_mmhg: Option<[f64; 2]>,
    pub respiratory_rate_bpm: Option<f64>,
    pub estimated_etco2_mmhg: Option<f64>,
    pub cardiac_output_l_min: Option<f64>,
}

#[derive(Clone)]
pub struct MonitorModel {
    patient: Patient,
    history: WaveHistory,
    paused: bool,
    remainder: Duration,
    limited: bool,
    last_ventricular: Option<Duration>,
    last_ejection: Option<Duration>,
    cuff: NibpCuff,
    capnograph: Capnograph,
    capture: Option<EcgCapture>,
}

impl MonitorModel {
    /// Precondition an explicitly configured patient before displaying measurements.
    pub fn from_patient(patient: Patient) -> Result<Self, InputError> {
        Self::precondition(patient)
    }

    /// Reproducible live demo with breathing-linked and stochastic physiological variation.
    pub fn resting_demo() -> Result<Self, InputError> {
        let mut patient = scenarios::normal_sinus()?;
        let mut controls = patient.controls();
        let breathing = &mut controls.respiratory;
        // Center the stronger variation at a normal rate and approximately 40 mmHg CO2.
        let ventilation = 3.8;
        breathing.frequency_bpm = 15.0;
        breathing.tidal_volume_l = breathing.dead_space_l + ventilation / breathing.frequency_bpm;
        patient.set_controls(controls)?;
        patient.set_breath_resolved_ventilation(true);
        patient.set_variability(
            RandomSeed(42),
            PatientVariabilityParameters::pronounced_respiratory(),
        )?;
        Self::precondition(patient)
    }

    /// Fixed reference baseline without physiological variability.
    pub fn normal_sinus() -> Result<Self, InputError> {
        Self::precondition(scenarios::normal_sinus()?)
    }

    fn precondition(patient: Patient) -> Result<Self, InputError> {
        let mut model = Self {
            patient,
            history: WaveHistory::new(),
            paused: false,
            remainder: Duration::ZERO,
            limited: false,
            last_ventricular: None,
            last_ejection: None,
            cuff: NibpCuff::new(),
            capnograph: Capnograph::default(),
            capture: None,
        };
        model.cuff.next_due = Duration::from_millis(PRECONDITION_STEPS as u64);
        for _ in 0..PRECONDITION_STEPS {
            model.sample()?;
        }
        Ok(model)
    }

    pub fn output(&self) -> PatientOutput {
        self.patient.output()
    }

    pub fn variability_enabled(&self) -> bool {
        self.patient.variability().is_some()
    }

    pub fn history(&self) -> &WaveHistory {
        &self.history
    }

    pub fn cuff(&self) -> &NibpCuff {
        &self.cuff
    }

    pub fn measure_nibp(&mut self) {
        if !self.paused {
            self.cuff.start(self.output().elapsed);
        }
    }

    pub fn capture(&self) -> Option<&EcgCapture> {
        self.capture.as_ref()
    }

    pub fn start_capture(&mut self) {
        if !self.paused && !self.capture.as_ref().is_some_and(EcgCapture::recording) {
            self.capture = Some(EcgCapture::new(self.output().elapsed));
        }
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.remainder = Duration::ZERO;
    }

    pub fn limited(&self) -> bool {
        self.limited
    }

    /// Drop excessive wall-clock lag, not physiological steps or retained samples.
    pub fn advance_wall_time(&mut self, elapsed: Duration) -> Result<(), InputError> {
        if self.paused {
            return Ok(());
        }
        self.limited = elapsed > MAX_FRAME_ADVANCE;
        let budget = elapsed.min(MAX_FRAME_ADVANCE) + self.remainder;
        let steps = budget.as_millis() as u64;
        self.remainder = budget - Duration::from_millis(steps);
        for _ in 0..steps {
            if let Err(error) = self.sample() {
                self.paused = true;
                if let Some(capture) = &mut self.capture {
                    capture.interrupt();
                }
                return Err(error);
            }
        }
        Ok(())
    }

    pub fn vitals(&self) -> Vitals {
        let output = self.output();
        let fresh = |last: Option<Duration>, timeout| {
            last.is_some_and(|last| output.elapsed.saturating_sub(last) <= timeout)
        };
        let ventricular_fresh = fresh(self.last_ventricular, Duration::from_secs(3));
        let pulse_fresh = fresh(self.last_ejection, Duration::from_secs(3));
        Vitals {
            heart_rate_bpm: ventricular_fresh
                .then_some(output.cardiac.last_ventricular_rate_bpm)
                .flatten(),
            blood_pressure_mmhg: self.cuff.reading.map(|reading| reading.pressure_mmhg),
            saturation_percent: if pulse_fresh && output.circulation.systemic_flow_l_min > 0.1 {
                output
                    .respiratory
                    .arterial_blood_gas
                    .map(|gas| gas.oxygen_saturation.get::<percent>())
            } else {
                None
            },
            respiratory_rate_bpm: self.capnograph.respiratory_rate(output.elapsed),
            estimated_etco2_mmhg: self.capnograph.etco2(output.elapsed),
            cardiac_output_l_min: output.circulation.cardiac_output_l_min,
        }
    }

    fn sample(&mut self) -> Result<(), InputError> {
        let output = self.patient.try_sample()?;
        if output.cardiac.ventricular_activation {
            self.last_ventricular = Some(output.elapsed);
        }
        if output.circulation.ejected_volume_l > 0.0 {
            self.last_ejection = Some(output.elapsed);
        }
        let pressure = self
            .last_ejection
            .filter(|last| output.elapsed.saturating_sub(*last) <= Duration::from_secs(3))
            .and_then(|_| {
                output
                    .circulation
                    .systolic_mmhg
                    .zip(output.circulation.diastolic_mmhg)
                    .map(|(systolic, diastolic)| [systolic, diastolic])
            });
        self.cuff
            .advance(output.elapsed, Duration::from_millis(1), pressure);
        let controls = self.patient.controls().respiratory;
        let expired_co2_mmhg = self.capnograph.advance(
            output.elapsed,
            Duration::from_millis(1),
            self.patient.respiratory().breath_phase(),
            output.respiratory.alveolar_co2_mmhg,
            controls.frequency_bpm > 0.0 && controls.tidal_volume_l > controls.dead_space_l,
        );
        if let Some(capture) = &mut self.capture {
            capture.push(output.elapsed, output.ecg.leads_mv);
        }
        self.history.push(WaveSample {
            elapsed: output.elapsed,
            ecg_mv: output.ecg.leads_mv,
            expired_co2_mmhg,
            airflow_l_s: output.respiratory.airflow_l_s,
        });
        Ok(())
    }

    /// Breathing morphology currently applied to the respiratory model and capnograph.
    #[must_use]
    pub fn breathing_morphology(&self) -> crate::physiology::respiratory::BreathingMorphology {
        self.patient.respiratory().morphology()
    }

    /// Switch between normal rounded breathing and obstructive (sharkfin) morphology.
    /// Invalid values are rejected before any model changes.
    pub fn set_breathing_morphology(
        &mut self,
        morphology: crate::physiology::respiratory::BreathingMorphology,
    ) -> Result<(), crate::physiology::InputError> {
        self.patient.set_breathing_morphology(morphology)?;
        self.capnograph.set_morphology(morphology);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physiology::cardiac::{Rhythm, ecg::Lead};

    fn assert_normal(vitals: Vitals) {
        assert!(
            (60.0..=100.0).contains(&vitals.heart_rate_bpm.unwrap()),
            "{vitals:?}"
        );
        assert!(
            (95.0..=100.0).contains(&vitals.saturation_percent.unwrap()),
            "{vitals:?}"
        );
        let [systolic, diastolic] = vitals.blood_pressure_mmhg.unwrap();
        assert!((90.0..=120.0).contains(&systolic), "{vitals:?}");
        assert!((60.0..=80.0).contains(&diastolic), "{vitals:?}");
        assert!(
            (12.0 - 1e-6..=20.0).contains(&vitals.respiratory_rate_bpm.unwrap()),
            "{vitals:?}"
        );
        assert!(
            (4.0..=8.0).contains(&vitals.cardiac_output_l_min.unwrap()),
            "{vitals:?}"
        );
        assert!(
            (35.0..=45.0).contains(&vitals.estimated_etco2_mmhg.unwrap()),
            "{vitals:?}"
        );
    }

    #[test]
    fn normal_sinus_monitor_displays_live_normal_vitals_and_shared_ecg_sources() {
        let mut model = MonitorModel::normal_sinus().unwrap();
        assert_normal(model.vitals());
        assert_eq!(model.output().cardiac.rhythm, Rhythm::NormalSinus);
        let before = model.output();
        let cuff_before = model.cuff.reading;
        model.start_capture();
        for _ in 0..300 {
            model.advance_wall_time(Duration::from_millis(100)).unwrap();
            assert_normal(model.vitals());
        }
        assert_eq!(model.cuff.reading, cuff_before);
        let capture = model.capture().unwrap();
        assert!(!capture.recording());
        assert_eq!(
            capture.samples().len(),
            super::super::capture::CAPTURE_SAMPLES
        );
        assert_eq!(
            capture.samples().last().unwrap().elapsed - capture.started,
            super::super::capture::CAPTURE_DURATION
        );
        for frame in capture.samples() {
            let leads = frame.leads_mv;
            assert!((leads[1] - leads[0] - leads[2]).abs() < 1e-12);
            assert!((leads[3] + (leads[0] + leads[1]) / 2.0).abs() < 1e-12);
            assert!(leads.iter().all(|value| value.is_finite()));
        }
        model.start_capture();
        model.advance_wall_time(Duration::from_millis(100)).unwrap();
        assert_eq!(model.capture().unwrap().samples().len(), 100);
        model.set_paused(true);
        model.advance_wall_time(Duration::from_secs(300)).unwrap();
        assert_eq!(model.capture().unwrap().samples().len(), 100);
        assert_eq!(model.cuff.reading, cuff_before);
        assert_eq!(
            model.output().elapsed - before.elapsed,
            Duration::from_millis(30_100)
        );
        assert!(
            model.output().cardiac.ventricular_activations > before.cardiac.ventricular_activations
        );
        let mut peak: f64 = 0.0;
        for sample in model.history.samples() {
            let leads = sample.ecg_mv;
            assert!(
                (leads[Lead::II as usize] - leads[Lead::I as usize] - leads[Lead::III as usize])
                    .abs()
                    < 1e-12
            );
            peak = peak.max(leads[Lead::II as usize].abs());
        }
        assert!(peak > 1e-6);
        assert!(
            (model.output().circulation.arterial_volume_l
                + model.output().circulation.venous_volume_l
                - 5.0)
                .abs()
                < 1e-9
        );
    }

    #[test]
    fn live_demo_varies_actual_beat_intervals_with_bounded_resting_vitals() {
        let mut model = MonitorModel::resting_demo().unwrap();
        let initial = model.clone();
        let mut rates = Vec::new();
        let mut heart_rate_range = [f64::INFINITY, f64::NEG_INFINITY];
        let mut respiratory_rate_range = [f64::INFINITY, f64::NEG_INFINITY];
        let mut co2_range = [f64::INFINITY, f64::NEG_INFINITY];
        let mut tidal_range = [f64::INFINITY, f64::NEG_INFINITY];
        let mut last_breath = model.output().respiratory.completed_breaths;
        let mut last_co2 = model.vitals().estimated_etco2_mmhg.unwrap();
        let mut largest_co2_step = 0.0_f64;
        let mut plateau_range = [f64::INFINITY, f64::NEG_INFINITY];
        let mut largest_plateau_change = 0.0_f64;
        let mut inspiratory = (0.0, 0);
        let mut expiratory = (0.0, 0);
        let mut last_activations = model.output().cardiac.ventricular_activations;
        for tick in 0..900 {
            model.advance_wall_time(Duration::from_millis(100)).unwrap();
            let vitals = model.vitals();
            assert_normal(vitals);
            let rate = vitals.heart_rate_bpm.unwrap();
            heart_rate_range[0] = heart_rate_range[0].min(rate);
            heart_rate_range[1] = heart_rate_range[1].max(rate);
            let respiratory_rate = vitals.respiratory_rate_bpm.unwrap();
            respiratory_rate_range[0] = respiratory_rate_range[0].min(respiratory_rate);
            respiratory_rate_range[1] = respiratory_rate_range[1].max(respiratory_rate);
            let co2 = vitals.estimated_etco2_mmhg.unwrap();
            co2_range[0] = co2_range[0].min(co2);
            co2_range[1] = co2_range[1].max(co2);
            let controls = model.patient.controls().respiratory;
            let tidal_volume = controls.dead_space_l
                + (controls.tidal_volume_l - controls.dead_space_l)
                    * model.patient.variability().unwrap().tidal_volume_factor;
            tidal_range[0] = tidal_range[0].min(tidal_volume);
            tidal_range[1] = tidal_range[1].max(tidal_volume);
            let output = model.output();
            if output.respiratory.completed_breaths != last_breath {
                largest_co2_step = largest_co2_step.max((co2 - last_co2).abs());
                last_breath = output.respiratory.completed_breaths;
                last_co2 = co2;
                largest_plateau_change =
                    largest_plateau_change.max(plateau_range[1] - plateau_range[0]);
                plateau_range = [f64::INFINITY, f64::NEG_INFINITY];
            }
            let phase = model.patient.respiratory().breath_phase();
            if output.cardiac.ventricular_activations != last_activations {
                if (0.15..0.40).contains(&phase) {
                    inspiratory.0 += rate;
                    inspiratory.1 += 1;
                } else if (0.65..0.90).contains(&phase) {
                    expiratory.0 += rate;
                    expiratory.1 += 1;
                }
                last_activations = output.cardiac.ventricular_activations;
            }
            if (0.50..0.96).contains(&phase) {
                plateau_range[0] = plateau_range[0].min(output.respiratory.alveolar_co2_mmhg);
                plateau_range[1] = plateau_range[1].max(output.respiratory.alveolar_co2_mmhg);
                assert_eq!(
                    model.history.samples().last().unwrap().expired_co2_mmhg,
                    output.respiratory.alveolar_co2_mmhg
                );
            }
            if tick < 100 {
                rates.push(output.cardiac.last_ventricular_rate_bpm);
            }
        }
        eprintln!(
            "Live profile: HR {heart_rate_range:?} bpm; RR {respiratory_rate_range:?}/min; \
             ETCO2 {co2_range:?} mmHg; max breath CO2 change {largest_co2_step:.3} mmHg; \
             max within-plateau change {largest_plateau_change:.3} mmHg; \
             tidal volume {tidal_range:?} L"
        );
        assert!(
            (22.0..=30.0).contains(&(heart_rate_range[1] - heart_rate_range[0])),
            "{heart_rate_range:?}"
        );
        assert!(respiratory_rate_range[1] - respiratory_rate_range[0] > 2.0);
        assert!(tidal_range[1] - tidal_range[0] > 0.08);
        assert!(co2_range[1] - co2_range[0] > 1.0, "{co2_range:?}");
        assert!(largest_co2_step > 0.25, "{largest_co2_step}");
        assert!(largest_plateau_change > 0.5, "{largest_plateau_change}");
        assert!(inspiratory.1 > 10 && expiratory.1 > 10);
        assert!(inspiratory.0 / inspiratory.1 as f64 > expiratory.0 / expiratory.1 as f64 + 8.0);
        model = initial;
        for rate in rates {
            // Frame cadence cannot change the seeded trajectory.
            model.advance_wall_time(Duration::from_millis(40)).unwrap();
            model.advance_wall_time(Duration::from_millis(60)).unwrap();
            assert_eq!(model.output().cardiac.last_ventricular_rate_bpm, rate);
        }
    }

    #[test]
    fn pauses_stalls_and_failures_cannot_create_unbounded_backlog() {
        let mut model = MonitorModel::normal_sinus().unwrap();
        model.start_capture();
        let before = model.output();
        model.set_paused(true);
        model.advance_wall_time(Duration::MAX).unwrap();
        assert_eq!(model.output(), before);
        model.set_paused(false);
        model.advance_wall_time(Duration::MAX).unwrap();
        assert_eq!(model.output().elapsed - before.elapsed, MAX_FRAME_ADVANCE);
        assert!(model.limited());
        let elapsed = model.output().elapsed;
        model.advance_wall_time(Duration::from_micros(400)).unwrap();
        model.advance_wall_time(Duration::from_micros(600)).unwrap();
        assert_eq!(model.output().elapsed - elapsed, Duration::from_millis(1));
        assert!(!model.limited());
        let mut invalid = model.patient.circulation().parameters();
        invalid.systemic_resistance_mmhg_min_l = 1e-320;
        model.patient.set_hemodynamic_parameters(invalid).unwrap();
        let before = model.output();
        assert!(model.advance_wall_time(Duration::from_millis(16)).is_err());
        assert!(model.paused());
        assert!(model.capture().unwrap().status().starts_with("INTERRUPTED"));
        assert_eq!(model.output(), before);
    }

    #[test]
    fn long_running_wave_history_reuses_capacity_and_discards_oldest_samples() {
        let mut history = WaveHistory::new();
        let capacity = history.samples.capacity();
        for tick in 1..=1_000_000 {
            history.push(WaveSample {
                elapsed: Duration::from_millis(tick),
                ecg_mv: [0.0; 12],
                expired_co2_mmhg: 0.0,
                airflow_l_s: 0.0,
            });
        }
        assert_eq!(history.samples.len(), HISTORY_SAMPLES);
        assert_eq!(history.samples.capacity(), capacity);
        assert_eq!(
            history.samples.back().unwrap().elapsed.as_millis(),
            1_000_000
        );
        assert_eq!(
            history.samples.front().unwrap().elapsed.as_millis(),
            1_000_001 - HISTORY_SAMPLES as u128
        );
    }

    #[test]
    fn stopped_circulation_and_breathing_do_not_keep_stale_normal_readings() {
        let mut model = MonitorModel::normal_sinus().unwrap();
        let last_cuff = model.cuff.reading;
        model.measure_nibp();
        model.patient.set_rhythm(Rhythm::Asystole).unwrap();
        let mut controls = model.patient.controls();
        controls.respiratory.frequency_bpm = 0.0;
        model.patient.set_controls(controls).unwrap();
        for _ in 0..130 {
            model.advance_wall_time(Duration::from_millis(100)).unwrap();
        }
        let vitals = model.vitals();
        assert_eq!(vitals.heart_rate_bpm, None);
        assert_eq!(model.cuff.reading, last_cuff);
        assert!(model.cuff.failed);
        assert_eq!(
            vitals.blood_pressure_mmhg,
            last_cuff.map(|reading| reading.pressure_mmhg)
        );
        assert_eq!(vitals.saturation_percent, None);
        assert_eq!(vitals.respiratory_rate_bpm, None);
        assert_eq!(vitals.estimated_etco2_mmhg, None);
        assert_eq!(
            model.history.samples().last().unwrap().expired_co2_mmhg,
            0.0
        );
    }

    #[test]
    fn breathing_morphology_switching_updates_capnography_and_rejects_invalid() {
        let mut model = MonitorModel::normal_sinus().unwrap();
        // Normal morphology: capnogram shows a flat alveolar plateau mid-expiration.
        let mut plateau_samples = 0;
        for _ in 0..600 {
            model.advance_wall_time(Duration::from_millis(100)).unwrap();
            let phase = model.patient.respiratory().breath_phase();
            if (0.55..0.9).contains(&phase) {
                plateau_samples += 1;
            }
        }
        assert!(plateau_samples > 0);

        // Switch to obstructive morphology; ventilation and capnography continue.
        model
            .set_breathing_morphology(
                crate::physiology::respiratory::BreathingMorphology::obstructive(),
            )
            .unwrap();
        assert!(model.breathing_morphology().obstructive);
        let mut ventilated = 0;
        for _ in 0..300 {
            model.advance_wall_time(Duration::from_millis(100)).unwrap();
            if model.output().respiratory.airflow_l_s.abs() > 0.05 {
                ventilated += 1;
            }
        }
        assert!(ventilated > 0, "obstructive breathing must still ventilate");

        // Invalid morphology is rejected without changing state.
        let before = model.output();
        let mut invalid = crate::physiology::respiratory::BreathingMorphology::normal();
        invalid.inspiratory_fraction = 0.9;
        assert!(model.set_breathing_morphology(invalid).is_err());
        assert_eq!(model.output(), before);
    }
}
