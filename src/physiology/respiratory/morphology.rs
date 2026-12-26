//! Prescribed breathing-flow and capnogram morphology for teaching simulations.
//!
//! These are reduced-order waveform shapes calibrated against public reference
//! recordings (sleep/ICU respiratory effort channels, textbook normal and
//! obstructive capnograms) and clinical descriptions of the sharkfin sign.
//! They are illustrative teaching settings, not a respiratory-mechanics solver
//! and not clinically validated.

use crate::physiology::InputError;

/// Fraction of the breath cycle occupied by inspiration (I:E = ti/(1-ti)).
const DEFAULT_INSPIRATORY_FRACTION: f64 = 0.38;

/// Prescribed airway-flow morphology for displayed breathing waveforms and the
/// phase windows used by ventilation and capnography.
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct BreathingMorphology {
    /// Fraction of the breath cycle occupied by inspiration (I:E = ti/(1-ti)).
    pub inspiratory_fraction: f64,
    /// Obstructive morphology: prolonged expiration with an aspiratory sharkfin.
    pub obstructive: bool,
}

impl BreathingMorphology {
    /// Rounded normal breathing: I:E about 1:1.6 with smooth half-sine flow.
    #[must_use]
    pub fn normal() -> Self {
        Self {
            inspiratory_fraction: DEFAULT_INSPIRATORY_FRACTION,
            obstructive: false,
        }
    }

    /// Obstructive (asthma/COPD-like) morphology: short inspiration and prolonged
    /// expiration producing the sharkfin capnogram and expiratory flow limitation.
    #[must_use]
    pub fn obstructive() -> Self {
        Self {
            inspiratory_fraction: 0.30,
            obstructive: true,
        }
    }

    /// Validate morphology bounds; errors name the offending field.
    pub fn validate(&self) -> Result<(), InputError> {
        if !(0.15..=0.6).contains(&self.inspiratory_fraction) || !self.inspiratory_fraction.is_finite()
        {
            return Err(InputError {
                field: "breathing_morphology_inspiratory_fraction",
            });
        }
        Ok(())
    }

    /// Normalized instantaneous flow shape at breath phase in [0, 1), peak 1.
    /// Positive values are inspiration; the returned value is always >= 0.
    pub fn flow_shape(&self, phase: f64) -> f64 {
        let phase = phase.rem_euclid(1.0);
        let ti = self.inspiratory_fraction;
        if phase < ti {
            half_sine(phase / ti)
        } else {
            let te = (phase - ti) / (1.0 - ti);
            let shape = half_sine(te);
            if self.obstructive {
                // Expiratory flow limitation: a broad, flatter plateau instead of
                // a sharp expiratory peak.
                shape.powf(0.55)
            } else {
                shape
            }
        }
    }

    /// Signed airflow direction at breath phase in [0, 1): +1 inspiration, -1 expiration.
    pub fn flow_direction(&self, phase: f64) -> f64 {
        if phase.rem_euclid(1.0) < self.inspiratory_fraction {
            1.0
        } else {
            -1.0
        }
    }

    /// Expired-CO2 fraction of alveolar value at breath phase in [0, 1).
    ///
    /// Normal morphology: zero during inspiration (phase I), fast phase-II
    /// upstroke, flat phase-III alveolar plateau, sharp inspiratory downstroke.
    /// Obstructive morphology adds a slow rising phase III and an incomplete
    /// phase IV so end-tidal CO2 is approached asymptotically - the sharkfin.
    pub fn expired_co2_fraction(&self, phase: f64) -> f64 {
        expired_co2_fraction(phase.rem_euclid(1.0), self.obstructive)
    }
}

impl Default for BreathingMorphology {
    fn default() -> Self {
        Self::normal()
    }
}

fn half_sine(unit: f64) -> f64 {
    // sin^2 over [0, 1]: zero at both ends, peak at the middle. Smooth enough to
    // avoid square-wave stair steps while keeping closed-form phase integrals.
    let unit = unit.clamp(0.0, 1.0);
    (std::f64::consts::PI * unit).sin().powi(2)
}

/// Smoothstep easing (cubic Hermite) for capnogram edges: S-shaped instead of
/// a hard corner, matching the rounded phase II/IV transitions of real tracings.
fn smoothstep(unit: f64) -> f64 {
    let unit = unit.clamp(0.0, 1.0);
    unit * unit * (3.0 - 2.0 * unit)
}

fn expired_co2_fraction(phase: f64, obstructive: bool) -> f64 {
    if obstructive {
        // Phase I inspiration 0..0.30 (zero CO2), phase II rounded upstroke
        // 0.30..0.42, sloping phase III 0.42..0.93 rising toward but not reaching
        // alveolar, then a rapid inspiratory downstroke 0.93..1.0 returning to zero.
        if phase < 0.30 {
            0.0
        } else if phase < 0.42 {
            smoothstep((phase - 0.30) / 0.12)
        } else if phase < 0.93 {
            // Slope from ~0.55 at plateau start to 1.0 near end of expiration.
            0.55 + 0.45 * (phase - 0.42) / 0.51
        } else {
            smoothstep((1.0 - phase) / 0.07)
        }
    } else if phase < 0.40 {
        0.0
    } else if phase < 0.45 {
        smoothstep((phase - 0.40) / 0.05)
    } else if phase < 0.96 {
        1.0
    } else {
        smoothstep((1.0 - phase) / 0.04)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_flow_is_smooth_and_zero_at_phase_ends() {
        let morphology = BreathingMorphology::normal();
        for step in 0..=200 {
            let phase = step as f64 / 200.0;
            let shape = morphology.flow_shape(phase);
            assert!(shape.is_finite() && (0.0..=1.0).contains(&shape));
        }
        assert!(morphology.flow_shape(0.0).abs() < 1e-12);
        assert!(morphology.flow_shape(1.0 - 1e-9).abs() < 1e-6);
        // Peak at mid-inspiration.
        assert!(morphology.flow_shape(morphology.inspiratory_fraction / 2.0) > 0.99);
        // Rounded, not square: the flow spends most of the cycle below 90% of peak
        // (a square wave would sit at 1.0 for ~70% of the cycle).
        let mut above_ninety_percent = 0;
        for step in 0..1_000 {
            if morphology.flow_shape(step as f64 / 1_000.0) > 0.9 {
                above_ninety_percent += 1;
            }
        }
        assert!(above_ninety_percent < 350, "flow must not look square");
    }

    #[test]
    fn obstructive_flow_has_flatter_broader_expiration() {
        let normal = BreathingMorphology::normal();
        let obstructive = BreathingMorphology::obstructive();
        // Compare mid-expiration relative to each morphology's own expiration window.
        // Both peak at 1.0 mid-expiration; obstruction instead keeps MORE flow in
        // the early/mid expiration shoulder (the sharkfin's flat top).
        let early_normal = normal.flow_shape(normal.inspiratory_fraction + 0.25 * (1.0 - normal.inspiratory_fraction));
        let early_obstructive = obstructive.flow_shape(obstructive.inspiratory_fraction + 0.25 * (1.0 - obstructive.inspiratory_fraction));
        assert!(early_obstructive > early_normal, "obstructive expiration shoulder must stay broader");
        // Prolonged expiration relative to a shorter inspiration.
        assert!(obstructive.inspiratory_fraction < normal.inspiratory_fraction);
        assert!(obstructive.flow_direction(0.5) < 0.0);
        assert!(obstructive.flow_direction(0.1) > 0.0);
    }

    #[test]
    fn capnogram_shapes_match_textbook_morphology() {
        let normal = BreathingMorphology::normal();
        for phase in [0.0, 0.1, 0.2, 0.35] {
            assert_eq!(normal.expired_co2_fraction(phase), 0.0);
        }
        assert!((normal.expired_co2_fraction(0.7) - 1.0).abs() < 1e-12);
        assert!((normal.expired_co2_fraction(0.9) - 1.0).abs() < 1e-12);

        let obstructive = BreathingMorphology::obstructive();
        // Sloping phase III: later expiration is closer to alveolar than earlier.
        assert!(obstructive.expired_co2_fraction(0.6) < obstructive.expired_co2_fraction(0.8));
        assert!(obstructive.expired_co2_fraction(0.85) < 1.0);
        // End of expiration rises toward alveolar before the downstroke.
        assert!(obstructive.expired_co2_fraction(0.92) > obstructive.expired_co2_fraction(0.5));
    }

    #[test]
    fn invalid_inspiratory_fraction_is_rejected() {
        let mut morphology = BreathingMorphology::normal();
        for value in [0.9, 0.0, -0.1, f64::NAN, f64::INFINITY] {
            morphology.inspiratory_fraction = value;
            assert!(morphology.validate().is_err(), "{value}");
        }
        morphology.inspiratory_fraction = DEFAULT_INSPIRATORY_FRACTION;
        assert!(morphology.validate().is_ok());
    }
}