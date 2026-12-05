//! Conserved two-compartment systemic circulation with beat-driven ejection.
use crate::physiology::{InputError, input::nonnegative};
use std::time::Duration;

/// Volumes are liters, compliances L/mmHg, and resistance mmHg*min/L.
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct HemodynamicParameters {
    pub arterial_compliance_l_mmhg: f64,
    pub venous_compliance_l_mmhg: f64,
    pub arterial_unstressed_volume_l: f64,
    pub venous_unstressed_volume_l: f64,
    pub systemic_resistance_mmhg_min_l: f64,
    pub stroke_volume_l: f64,
}

impl HemodynamicParameters {
    fn validate(&self) -> Result<(), InputError> {
        positive(
            "arterial_compliance_l_mmhg",
            self.arterial_compliance_l_mmhg,
        )?;
        positive("venous_compliance_l_mmhg", self.venous_compliance_l_mmhg)?;
        positive(
            "systemic_resistance_mmhg_min_l",
            self.systemic_resistance_mmhg_min_l,
        )?;
        nonnegative(
            "arterial_unstressed_volume_l",
            self.arterial_unstressed_volume_l,
        )?;
        nonnegative(
            "venous_unstressed_volume_l",
            self.venous_unstressed_volume_l,
        )?;
        nonnegative("stroke_volume_l", self.stroke_volume_l)
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct HemodynamicState {
    pub arterial_volume_l: f64,
    pub venous_volume_l: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CirculationModelOutput {
    pub elapsed: Duration,
    pub arterial_volume_l: f64,
    pub venous_volume_l: f64,
    pub arterial_pressure_mmhg: f64,
    pub venous_pressure_mmhg: f64,
    /// Average systemic outflow over the last millisecond; used as lung flow.
    pub systemic_flow_l_min: f64,
    /// Exponentially smoothed ejected volume per minute, unavailable until the first beat.
    pub cardiac_output_l_min: Option<f64>,
    pub ejected_volume_l: f64,
    /// Previous completed beat-to-beat pressure extrema.
    pub systolic_mmhg: Option<f64>,
    pub diastolic_mmhg: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CirculationModel {
    parameters: HemodynamicParameters,
    output: CirculationModelOutput,
    cycle_min: Option<f64>,
    cycle_max: Option<f64>,
}

impl CirculationModel {
    pub fn new(
        parameters: HemodynamicParameters,
        initial: HemodynamicState,
    ) -> Result<Self, InputError> {
        parameters.validate()?;
        nonnegative("arterial_volume_l", initial.arterial_volume_l)?;
        nonnegative("venous_volume_l", initial.venous_volume_l)?;
        nonnegative(
            "total_blood_volume_l",
            initial.arterial_volume_l + initial.venous_volume_l,
        )?;
        let arterial = pressure(
            initial.arterial_volume_l,
            parameters.arterial_unstressed_volume_l,
            parameters.arterial_compliance_l_mmhg,
        );
        let venous = pressure(
            initial.venous_volume_l,
            parameters.venous_unstressed_volume_l,
            parameters.venous_compliance_l_mmhg,
        );
        nonnegative("arterial_pressure_mmhg", arterial)?;
        nonnegative("venous_pressure_mmhg", venous)?;
        Ok(Self {
            parameters,
            output: CirculationModelOutput {
                elapsed: Duration::ZERO,
                arterial_volume_l: initial.arterial_volume_l,
                venous_volume_l: initial.venous_volume_l,
                arterial_pressure_mmhg: arterial,
                venous_pressure_mmhg: venous,
                systemic_flow_l_min: 0.0,
                cardiac_output_l_min: None,
                ejected_volume_l: 0.0,
                systolic_mmhg: None,
                diastolic_mmhg: None,
            },
            cycle_min: None,
            cycle_max: None,
        })
    }

    pub fn parameters(&self) -> HemodynamicParameters {
        self.parameters
    }
    pub fn output(&self) -> CirculationModelOutput {
        self.output
    }

    /// Change vascular and ejection parameters without changing stored blood volumes.
    pub fn set_parameters(&mut self, parameters: HemodynamicParameters) -> Result<(), InputError> {
        parameters.validate()?;
        let arterial = pressure(
            self.output.arterial_volume_l,
            parameters.arterial_unstressed_volume_l,
            parameters.arterial_compliance_l_mmhg,
        );
        let venous = pressure(
            self.output.venous_volume_l,
            parameters.venous_unstressed_volume_l,
            parameters.venous_compliance_l_mmhg,
        );
        nonnegative("arterial_pressure_mmhg", arterial)?;
        nonnegative("venous_pressure_mmhg", venous)?;
        self.parameters = parameters;
        self.output.arterial_pressure_mmhg = arterial;
        self.output.venous_pressure_mmhg = venous;
        self.output.systolic_mmhg = None;
        self.output.diastolic_mmhg = None;
        self.cycle_min = None;
        self.cycle_max = None;
        Ok(())
    }

    /// Advance one millisecond, optionally ejecting one stroke; errors are atomic.
    pub fn advance(
        &mut self,
        ventricular_activation: bool,
    ) -> Result<CirculationModelOutput, InputError> {
        self.advance_with_stroke_volume(ventricular_activation, self.parameters.stroke_volume_l)
    }

    pub(crate) fn advance_with_stroke_volume(
        &mut self,
        ventricular_activation: bool,
        stroke_volume_l: f64,
    ) -> Result<CirculationModelOutput, InputError> {
        nonnegative("stroke_volume_l", stroke_volume_l)?;
        let next =
            crate::physiology::coupling::next_time(self.output.elapsed, Duration::from_millis(1))?;
        let mut candidate = self.clone();
        candidate.step(next, ventricular_activation, stroke_volume_l)?;
        *self = candidate;
        Ok(self.output)
    }

    fn step(&mut self, next: Duration, beat: bool, stroke_volume_l: f64) -> Result<(), InputError> {
        let p = self.parameters;
        let arterial = self.output.arterial_pressure_mmhg;
        let venous = self.output.venous_pressure_mmhg;
        let gradient = (arterial - venous).max(0.0);
        // The pressure-volume relation is piecewise linear at unstressed volume.
        // A 1 ms explicit outflow is capped at pressure equalization.
        let conductance = 1.0 / p.arterial_compliance_l_mmhg + 1.0 / p.venous_compliance_l_mmhg;
        let proposed = gradient / p.systemic_resistance_mmhg_min_l / 60_000.0;
        nonnegative("systemic_transfer_l", proposed)?;
        let transfer = proposed
            .min(gradient / conductance)
            .min(self.output.arterial_volume_l);
        self.output.arterial_volume_l -= transfer;
        self.output.venous_volume_l += transfer;
        self.output.systemic_flow_l_min = transfer * 60_000.0;
        self.output.ejected_volume_l = 0.0;
        if let Some(output) = &mut self.output.cardiac_output_l_min {
            *output *= (-0.001_f64 / 5.0).exp();
        }
        let before_beat = pressure(
            self.output.arterial_volume_l,
            p.arterial_unstressed_volume_l,
            p.arterial_compliance_l_mmhg,
        );
        if let Some(min) = &mut self.cycle_min {
            *min = min.min(before_beat);
        }
        if let Some(max) = &mut self.cycle_max {
            *max = max.max(before_beat);
        }
        if beat {
            if let (Some(min), Some(max)) = (self.cycle_min, self.cycle_max) {
                self.output.diastolic_mmhg = Some(min);
                self.output.systolic_mmhg = Some(max);
            }
            let stroke = stroke_volume_l.min(self.output.venous_volume_l);
            self.output.venous_volume_l -= stroke;
            self.output.arterial_volume_l += stroke;
            self.output.ejected_volume_l = stroke;
            *self.output.cardiac_output_l_min.get_or_insert(0.0) += stroke * 60.0 / 5.0;
            let after_beat = pressure(
                self.output.arterial_volume_l,
                p.arterial_unstressed_volume_l,
                p.arterial_compliance_l_mmhg,
            );
            self.cycle_min = Some(after_beat);
            self.cycle_max = Some(after_beat);
        }
        self.output.arterial_pressure_mmhg = pressure(
            self.output.arterial_volume_l,
            p.arterial_unstressed_volume_l,
            p.arterial_compliance_l_mmhg,
        );
        self.output.venous_pressure_mmhg = pressure(
            self.output.venous_volume_l,
            p.venous_unstressed_volume_l,
            p.venous_compliance_l_mmhg,
        );
        nonnegative("arterial_volume_l", self.output.arterial_volume_l)?;
        nonnegative("venous_volume_l", self.output.venous_volume_l)?;
        nonnegative("arterial_pressure_mmhg", self.output.arterial_pressure_mmhg)?;
        nonnegative("venous_pressure_mmhg", self.output.venous_pressure_mmhg)?;
        nonnegative("systemic_flow_l_min", self.output.systemic_flow_l_min)?;
        if let Some(output) = self.output.cardiac_output_l_min {
            nonnegative("cardiac_output_l_min", output)?;
        }
        self.output.elapsed = next;
        Ok(())
    }
}

fn positive(field: &'static str, value: f64) -> Result<(), InputError> {
    nonnegative(field, value)?;
    if value == 0.0 {
        return Err(InputError { field });
    }
    Ok(())
}

fn pressure(volume: f64, unstressed: f64, compliance: f64) -> f64 {
    (volume - unstressed).max(0.0) / compliance
}
