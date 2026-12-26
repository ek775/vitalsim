use std::time::Duration;

use crate::physiology::respiratory::BreathingMorphology;

pub const CUFF_INTERVAL: Duration = Duration::from_secs(300);
pub const CUFF_CYCLE: Duration = Duration::from_secs(12);
const CAPNO_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CuffReading {
    pub pressure_mmhg: [f64; 2],
    pub measured_at: Duration,
}

/// Reduced-order cuff acquisition, not an oscillometric pneumatic model.
#[derive(Clone)]
pub struct NibpCuff {
    pub reading: Option<CuffReading>,
    pub next_due: Duration,
    pub started: Option<Duration>,
    pub failed: bool,
    pressure_integral: [f64; 2],
    valid_seconds: f64,
}

impl NibpCuff {
    pub fn new() -> Self {
        Self {
            reading: None,
            next_due: CUFF_CYCLE,
            started: None,
            failed: false,
            pressure_integral: [0.0; 2],
            valid_seconds: 0.0,
        }
    }

    pub fn start(&mut self, now: Duration) {
        if self.started.is_none() {
            self.started = Some(now);
            self.pressure_integral = [0.0; 2];
            self.valid_seconds = 0.0;
            self.failed = false;
        }
    }

    pub fn advance(&mut self, now: Duration, dt: Duration, pressure: Option<[f64; 2]>) {
        if self.started.is_none() && now.saturating_add(CUFF_CYCLE) >= self.next_due {
            self.start(now);
        }
        let Some(started) = self.started else {
            return;
        };
        // Do not count the step that led up to inflation, or time after deflation.
        let end = now.min(started.saturating_add(CUFF_CYCLE));
        let begin = now.saturating_sub(dt).max(started);
        let seconds = end.saturating_sub(begin).as_secs_f64();
        if let Some(pressure) = pressure {
            for (integral, value) in self.pressure_integral.iter_mut().zip(pressure) {
                *integral += value * seconds;
            }
            self.valid_seconds += seconds;
        }
        if now.saturating_sub(started) >= CUFF_CYCLE {
            self.failed =
                pressure.is_none() || self.valid_seconds < CUFF_CYCLE.as_secs_f64() * 0.75;
            if !self.failed {
                self.reading = Some(CuffReading {
                    pressure_mmhg: self
                        .pressure_integral
                        .map(|value| value / self.valid_seconds),
                    measured_at: now,
                });
            }
            self.started = None;
            self.next_due = now.saturating_add(CUFF_INTERVAL);
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct CapnoReading {
    at: Duration,
    etco2_mmhg: f64,
    rate_bpm: Option<f64>,
}

/// An illustrative expired-gas instrument driven by alveolar gas and breath phase.
#[derive(Clone)]
pub struct Capnograph {
    previous_phase: f64,
    previous_breath: Option<Duration>,
    plateau_integral: f64,
    plateau_seconds: f64,
    reading: Option<CapnoReading>,
    morphology: BreathingMorphology,
}

impl Default for Capnograph {
    fn default() -> Self {
        Self {
            previous_phase: 0.0,
            previous_breath: None,
            plateau_integral: 0.0,
            plateau_seconds: 0.0,
            reading: None,
            morphology: BreathingMorphology::normal(),
        }
    }
}

impl Capnograph {
    /// Set the capnogram morphology (normal vs obstructive/sharkfin).
    pub fn set_morphology(&mut self, morphology: BreathingMorphology) {
        self.morphology = morphology;
    }

    pub fn advance(
        &mut self,
        now: Duration,
        dt: Duration,
        phase: f64,
        alveolar_co2_mmhg: f64,
        ventilating: bool,
    ) -> f64 {
        let wrapped = phase < self.previous_phase;
        self.previous_phase = phase;
        if !ventilating {
            self.plateau_integral = 0.0;
            self.plateau_seconds = 0.0;
            self.previous_breath = None;
            return 0.0;
        }
        if wrapped {
            if self.plateau_seconds > 0.0 {
                self.reading = Some(CapnoReading {
                    at: now,
                    etco2_mmhg: self.plateau_integral / self.plateau_seconds,
                    rate_bpm: self
                        .previous_breath
                        .map(|last| 60.0 / now.saturating_sub(last).as_secs_f64()),
                });
                self.previous_breath = Some(now);
            }
            self.plateau_integral = 0.0;
            self.plateau_seconds = 0.0;
        }
        let co2 = self.morphology.expired_co2_fraction(phase) * alveolar_co2_mmhg;
        // Average the late-expiratory plateau, not the zero-CO2 inspiratory interval.
        if (0.50..0.96).contains(&phase) {
            let seconds = dt.as_secs_f64();
            self.plateau_integral += co2 * seconds;
            self.plateau_seconds += seconds;
        }
        co2
    }

    pub fn etco2(&self, now: Duration) -> Option<f64> {
        self.fresh(now).map(|reading| reading.etco2_mmhg)
    }

    pub fn respiratory_rate(&self, now: Duration) -> Option<f64> {
        self.fresh(now).and_then(|reading| reading.rate_bpm)
    }

    fn fresh(&self, now: Duration) -> Option<CapnoReading> {
        self.reading
            .filter(|reading| now.saturating_sub(reading.at) <= CAPNO_TIMEOUT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(value: u64) -> Duration {
        Duration::from_secs(value)
    }

    #[test]
    fn cuff_holds_results_for_five_minutes_then_replaces_only_after_acquisition() {
        let mut cuff = NibpCuff::new();
        cuff.start(Duration::ZERO);
        for tick in 1..=12 {
            cuff.advance(seconds(tick), seconds(1), Some([115.0, 75.0]));
        }
        let baseline = cuff.reading.unwrap();
        assert_eq!(baseline.measured_at, seconds(12));
        assert_eq!(cuff.next_due, seconds(312));
        for tick in 13..312 {
            cuff.advance(seconds(tick), seconds(1), Some([90.0, 60.0]));
            assert_eq!(cuff.reading, Some(baseline));
            assert_eq!(cuff.started.is_some(), tick >= 300);
        }
        cuff.advance(seconds(312), seconds(1), Some([90.0, 60.0]));
        assert_eq!(cuff.reading.unwrap().pressure_mmhg, [90.0, 60.0]);
        assert_eq!(cuff.reading.unwrap().measured_at, seconds(312));
        assert_eq!(cuff.next_due, seconds(612));
        assert!(!cuff.failed);
    }

    #[test]
    fn manual_cuff_failure_preserves_last_timestamp_and_retries_on_schedule() {
        let mut cuff = NibpCuff::new();
        cuff.start(Duration::ZERO);
        cuff.advance(seconds(12), seconds(12), Some([115.0, 75.0]));
        let baseline = cuff.reading;
        cuff.start(seconds(20));
        cuff.start(seconds(25));
        assert_eq!(cuff.started, Some(seconds(20)));
        cuff.advance(seconds(32), seconds(12), None);
        assert!(cuff.failed);
        assert_eq!(cuff.reading, baseline);
        assert_eq!(cuff.next_due, seconds(332));
        cuff.advance(seconds(320), seconds(1), None);
        assert_eq!(cuff.started, Some(seconds(320)));
        cuff.advance(seconds(332), seconds(12), Some([100.0, 65.0]));
        assert!(!cuff.failed);
        assert_eq!(cuff.reading.unwrap().pressure_mmhg, [100.0, 65.0]);
    }

    #[test]
    fn cuff_requires_sustained_pulses_and_a_pulse_at_completion() {
        for (valid_seconds, final_pressure) in [(7, Some([115.0, 75.0])), (11, None)] {
            let mut cuff = NibpCuff::new();
            cuff.start(Duration::ZERO);
            cuff.advance(
                seconds(valid_seconds),
                seconds(valid_seconds),
                Some([115.0, 75.0]),
            );
            cuff.advance(seconds(11), seconds(11 - valid_seconds), None);
            cuff.advance(seconds(12), seconds(1), final_pressure);
            assert!(cuff.failed);
            assert!(cuff.reading.is_none());
        }
    }

    #[test]
    fn healthy_capnogram_has_zero_inspiration_fast_edges_and_flat_alveolar_plateau() {
        let morphology = BreathingMorphology::normal();
        for phase in [0.0, 0.2, 0.39] {
            assert_eq!(morphology.expired_co2_fraction(phase) * 40.0, 0.0);
        }
        for phase in [0.45, 0.6, 0.8, 0.95] {
            assert_eq!(morphology.expired_co2_fraction(phase) * 40.0, 40.0);
        }
        assert!((morphology.expired_co2_fraction(0.425) * 40.0 - 20.0).abs() < 1e-10);
        assert!((morphology.expired_co2_fraction(0.98) * 40.0 - 20.0).abs() < 1e-10);
    }

    #[test]
    fn obstructive_capnogram_has_sloping_plateau_and_sharkfin_rise() {
        let morphology = BreathingMorphology::obstructive();
        // Phase III slopes upward: later expiration is closer to alveolar.
        let early = morphology.expired_co2_fraction(0.55);
        let late = morphology.expired_co2_fraction(0.85);
        assert!(late > early, "sharkfin slope missing");
        // End-expiratory value approaches but does not exceed the alveolar plateau.
        assert!(morphology.expired_co2_fraction(0.92) <= 1.0 + 1e-12);
        // Inspiration still contributes no expired CO2.
        assert_eq!(morphology.expired_co2_fraction(0.1), 0.0);
    }

    #[test]
    fn capnography_weights_plateau_by_time_tracks_gas_changes_and_expires_in_apnea() {
        let mut capno = Capnograph::default();
        capno.advance(seconds(1), seconds(1), 0.2, 0.0, true);
        capno.advance(seconds(2), seconds(1), 0.6, 36.0, true);
        capno.advance(seconds(5), seconds(3), 0.8, 40.0, true);
        capno.advance(seconds(6), seconds(1), 0.0, 0.0, true);
        assert_eq!(capno.etco2(seconds(6)), Some(39.0));
        assert_eq!(capno.respiratory_rate(seconds(6)), None);
        capno.advance(seconds(10), seconds(4), 0.8, 44.0, true);
        capno.advance(seconds(11), seconds(1), 0.0, 0.0, true);
        assert_eq!(capno.etco2(seconds(11)), Some(44.0));
        assert_eq!(capno.respiratory_rate(seconds(11)), Some(12.0));
        assert_eq!(
            capno.advance(seconds(12), seconds(1), 0.8, 44.0, false),
            0.0
        );
        assert_eq!(capno.etco2(seconds(22)), None);
        assert_eq!(capno.respiratory_rate(seconds(22)), None);
        capno.advance(seconds(23), seconds(1), 0.0, 0.0, true);
        // Apnea cannot leave a partial plateau to publish on the next phase wrap.
        assert_eq!(capno.etco2(seconds(23)), None);
    }
}
