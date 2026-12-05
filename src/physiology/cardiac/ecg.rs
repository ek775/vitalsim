//! Quasi-static ECG forward projection. See docs/physiology/cardiac/waveform.md.
use std::{f64::consts::PI, time::Duration};

use crate::physiology::InputError;

/// Array order for the ten physical electrodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum Electrode {
    Ra,
    La,
    Ll,
    Rl,
    V1,
    V2,
    V3,
    V4,
    V5,
    V6,
}

impl Electrode {
    pub const ALL: [Self; 10] = [
        Self::Ra,
        Self::La,
        Self::Ll,
        Self::Rl,
        Self::V1,
        Self::V2,
        Self::V3,
        Self::V4,
        Self::V5,
        Self::V6,
    ];
}

/// Array order for the twelve derived leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum Lead {
    I,
    II,
    III,
    Avr,
    Avl,
    Avf,
    V1,
    V2,
    V3,
    V4,
    V5,
    V6,
}

impl Lead {
    pub const ALL: [Self; 12] = [
        Self::I,
        Self::II,
        Self::III,
        Self::Avr,
        Self::Avl,
        Self::Avf,
        Self::V1,
        Self::V2,
        Self::V3,
        Self::V4,
        Self::V5,
        Self::V6,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurrentDipole {
    /// [patient-left, inferior, anterior] in meters, relative to the heart region.
    pub position_m: [f64; 3],
    pub moment_a_m: [f64; 3],
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct SourceProjection {
    directions: [[f64; 3]; 10],
    scales: [f64; 10],
}

impl SourceProjection {
    pub(super) fn accumulate(&self, moment: [f64; 3], potentials: &mut [f64; 10]) {
        for ((potential, direction), scale) in
            potentials.iter_mut().zip(self.directions).zip(self.scales)
        {
            *potential += dot(moment, direction) * scale;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EcgSample {
    pub elapsed: Duration,
    /// Potentials relative to infinity, indexed by `Electrode`.
    pub electrodes_mv: [f64; 10],
    /// Differential lead voltages, indexed by `Lead`.
    pub leads_mv: [f64; 12],
}

impl EcgSample {
    pub fn from_electrodes(
        elapsed: Duration,
        electrodes_mv: [f64; 10],
    ) -> Result<Self, InputError> {
        finite("ecg_electrode_potential_mv", &electrodes_mv)?;
        let ra = electrodes_mv[Electrode::Ra as usize];
        let la = electrodes_mv[Electrode::La as usize];
        let ll = electrodes_mv[Electrode::Ll as usize];
        let wilson = ra / 3.0 + la / 3.0 + ll / 3.0;
        let mut leads_mv = [0.0; 12];
        leads_mv[..6].copy_from_slice(&[
            la - ra,
            ll - ra,
            ll - la,
            ra - (la / 2.0 + ll / 2.0),
            la - (ra / 2.0 + ll / 2.0),
            ll - (ra / 2.0 + la / 2.0),
        ]);
        for (lead, electrode) in leads_mv[6..].iter_mut().zip(&electrodes_mv[4..]) {
            *lead = electrode - wilson;
        }
        finite("ecg_lead_voltage_mv", &leads_mv)?;
        Ok(Self {
            elapsed,
            electrodes_mv,
            leads_mv,
        })
    }
}

/// Homogeneous dipole projection with effective limb-root pickup sites.
/// No explicit torso boundary, limb mesh, electrode impedance, or lung model.
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct TorsoModel {
    pub conductivity_s_m: f64,
    /// Effective pickup sites indexed by `Electrode`, in meters
    /// [patient-left, inferior, anterior]. Limb sites represent conductive
    /// connections to the torso, not the physical wrist/ankle skin positions.
    pub electrodes_m: [[f64; 3]; 10],
}

impl Default for TorsoModel {
    fn default() -> Self {
        Self {
            conductivity_s_m: 0.2,
            // Illustrative effective limb roots and chest sites, not an atlas.
            electrodes_m: [
                [-0.12, -0.08, 0.0],
                [0.12, -0.08, 0.0],
                [0.04, 0.16, 0.0],
                [-0.04, 0.16, 0.0],
                [-0.02, 0.0, 0.11],
                [0.02, 0.0, 0.11],
                [0.055, 0.0225, 0.1025],
                [0.09, 0.045, 0.095],
                [0.15, 0.045, 0.06],
                [0.18, 0.045, 0.0],
            ],
        }
    }
}

impl TorsoModel {
    pub(super) fn source_projection(
        &self,
        position_m: [f64; 3],
    ) -> Result<SourceProjection, InputError> {
        finite("ecg_source_position_m", &position_m)?;
        let mut projection = SourceProjection {
            directions: [[0.0; 3]; 10],
            scales: [0.0; 10],
        };
        for (index, position) in self.electrodes_m.iter().enumerate() {
            let r = difference(*position, position_m);
            let distance = norm(r);
            positive("ecg_source_electrode_distance_m", distance)?;
            let scale = 1_000.0 / (4.0 * PI * self.conductivity_s_m * distance.powi(2));
            positive("ecg_forward_coefficient", scale)?;
            projection.directions[index] = r.map(|component| component / distance);
            projection.scales[index] = scale;
        }
        Ok(projection)
    }

    pub fn validate(&self) -> Result<(), InputError> {
        positive("ecg_torso_conductivity_s_m", self.conductivity_s_m)?;
        for position in &self.electrodes_m {
            finite("ecg_electrode_position_m", position)?;
        }
        Ok(())
    }

    /// Superpose p·r/(4*pi*sigma*|r|^3), converting volts to millivolts.
    pub fn capture(
        &self,
        elapsed: Duration,
        sources: &[CurrentDipole],
    ) -> Result<EcgSample, InputError> {
        self.validate()?;
        let mut electrodes_mv = [0.0; 10];
        for source in sources {
            finite("ecg_dipole_moment_a_m", &source.moment_a_m)?;
            self.source_projection(source.position_m)?
                .accumulate(source.moment_a_m, &mut electrodes_mv);
        }
        EcgSample::from_electrodes(elapsed, electrodes_mv)
    }
}

pub(super) fn difference(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(super) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn norm(vector: [f64; 3]) -> f64 {
    vector[0].hypot(vector[1]).hypot(vector[2])
}

pub(super) fn finite(field: &'static str, values: &[f64]) -> Result<(), InputError> {
    if values.iter().any(|value| !value.is_finite()) {
        return Err(InputError { field });
    }
    Ok(())
}

pub(super) fn positive(field: &'static str, value: f64) -> Result<(), InputError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(InputError { field });
    }
    Ok(())
}
