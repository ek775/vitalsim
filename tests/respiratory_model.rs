use std::time::Duration;

use uom::si::{pressure::millimeter_of_mercury, ratio::ratio};
use vitalsim::physiology::respiratory::{
    BreathingControls, GasModelParameters, GasModelState, RespiratoryModel,
};

fn parameters() -> GasModelParameters {
    GasModelParameters {
        alveolar_volume_l: 3.0,
        blood_volume_l: 5.0,
        dry_gas_pressure_mmhg: 713.0,
        hemoglobin_mmol_l: 2.3,
        oxygen_p50_mmhg: 26.8,
        oxygen_hill_coefficient: 2.7,
        co2_capacity_mmol_l_mmhg: 0.5,
        exchange_efficiency: 0.9,
    }
}

fn state() -> GasModelState {
    GasModelState {
        alveolar_o2_mmhg: 100.0,
        alveolar_co2_mmhg: 40.0,
        blood_o2_mmol_l: 7.0,
        blood_co2_mmol_l: 23.0,
    }
}

fn controls() -> BreathingControls {
    BreathingControls {
        frequency_bpm: 12.0,
        tidal_volume_l: 0.5,
        dead_space_l: 0.15,
        inspired_o2_fraction: 0.21,
        inspired_co2_fraction: 0.0,
        pulmonary_flow_l_min: 5.0,
        oxygen_consumption_mmol_min: 10.0,
        co2_production_mmol_min: 8.0,
    }
}

fn run(model: &mut RespiratoryModel, controls: &BreathingControls, ticks: usize, dt_ms: u64) {
    for _ in 0..ticks {
        model
            .advance(Duration::from_millis(dt_ms), controls)
            .unwrap();
    }
}

#[test]
fn breathing_counts_cycles_and_derives_arterial_gases() {
    let mut model = RespiratoryModel::new(parameters(), state()).unwrap();
    assert!(model.output().arterial_blood_gas.is_none());
    assert!(model.output().last_breath_rate_bpm.is_none());
    run(&mut model, &controls(), 1_000, 10);
    let output = model.output();
    assert_eq!(output.elapsed, Duration::from_secs(10));
    assert_eq!(output.completed_breaths, 2);
    assert!((output.last_breath_rate_bpm.unwrap() - 12.0).abs() < 1e-8);
    let arterial = output.arterial_blood_gas.unwrap();
    let po2 = arterial
        .oxygen_partial_pressure
        .get::<millimeter_of_mercury>();
    let saturation = arterial.oxygen_saturation.get::<ratio>();
    assert!(po2 > 0.0 && saturation > 0.0 && saturation < 1.0);
    assert!(arterial.oxygen_content.value > output.mixed_venous_blood_gas.oxygen_content.value);
}

#[test]
fn conserves_each_gas_without_ventilation_or_metabolism() {
    let mut model = RespiratoryModel::new(parameters(), state()).unwrap();
    let mut input = controls();
    input.frequency_bpm = 0.0;
    input.oxygen_consumption_mmol_min = 0.0;
    input.co2_production_mmol_min = 0.0;
    let total = |model: &RespiratoryModel| {
        let output = model.output();
        (
            output.alveolar_o2_mmhg * parameters().alveolar_volume_l / 19.341
                + output.mixed_venous_blood_gas.oxygen_content.value * parameters().blood_volume_l,
            output.alveolar_co2_mmhg * parameters().alveolar_volume_l / 19.341
                + output.mixed_venous_blood_gas.carbon_dioxide_content.value
                    * parameters().blood_volume_l,
        )
    };
    let before = total(&model);
    run(&mut model, &input, 2_000, 10);
    let after = total(&model);
    assert!((before.0 - after.0).abs() < 1e-9);
    assert!((before.1 - after.1).abs() < 1e-9);
    assert_eq!(model.output().completed_breaths, 0);
}

#[test]
fn inspired_oxygen_and_apnea_change_closed_loop_gases() {
    let initial = RespiratoryModel::new(parameters(), state()).unwrap();
    let mut oxygenated = initial.clone();
    let mut room_air = initial.clone();
    let mut apnea = initial;
    let normal = controls();
    let mut oxygen = normal;
    oxygen.inspired_o2_fraction = 1.0;
    let mut no_breaths = normal;
    no_breaths.frequency_bpm = 0.0;
    run(&mut oxygenated, &oxygen, 6_000, 10);
    run(&mut room_air, &normal, 6_000, 10);
    run(&mut apnea, &no_breaths, 6_000, 10);
    let oxygenated = oxygenated.output();
    let room_air = room_air.output();
    let apnea = apnea.output();
    assert!(oxygenated.alveolar_o2_mmhg > room_air.alveolar_o2_mmhg);
    assert!(
        oxygenated
            .arterial_blood_gas
            .unwrap()
            .oxygen_saturation
            .value
            > room_air.arterial_blood_gas.unwrap().oxygen_saturation.value
    );
    assert!(apnea.alveolar_o2_mmhg < room_air.alveolar_o2_mmhg);
    assert!(apnea.alveolar_co2_mmhg > room_air.alveolar_co2_mmhg);
    assert!(
        apnea.mixed_venous_blood_gas.oxygen_content.value
            < room_air.mixed_venous_blood_gas.oxygen_content.value
    );
}

#[test]
fn absent_flow_has_no_arterial_reading_and_metabolism_depletes_oxygen() {
    let mut model = RespiratoryModel::new(parameters(), state()).unwrap();
    let mut input = controls();
    input.pulmonary_flow_l_min = 0.0;
    input.frequency_bpm = 0.0;
    run(&mut model, &input, 10_000, 10);
    let output = model.output();
    assert!(output.arterial_blood_gas.is_none());
    assert!(output.mixed_venous_blood_gas.oxygen_content.value < state().blood_o2_mmol_l);
    assert!(output.mixed_venous_blood_gas.carbon_dioxide_content.value > state().blood_co2_mmol_l);
}

#[test]
fn invalid_input_and_overflow_do_not_mutate_state() {
    let mut model = RespiratoryModel::new(parameters(), state()).unwrap();
    let original = model.clone();
    let mut bad = controls();
    bad.dead_space_l = 1.0;
    assert!(model.advance(Duration::from_secs(1), &bad).is_err());
    assert_eq!(model, original);
    bad = controls();
    bad.inspired_o2_fraction = f64::NAN;
    assert!(model.advance(Duration::from_secs(1), &bad).is_err());
    assert_eq!(model, original);
    bad = controls();
    bad.frequency_bpm = f64::MAX;
    assert!(model.advance(Duration::from_secs(60), &bad).is_err());
    assert_eq!(model, original);
    assert_eq!(
        model.advance(Duration::ZERO, &controls()).unwrap(),
        original.output()
    );
    assert_eq!(model, original);
    let mut invalid_initial = state();
    invalid_initial.alveolar_o2_mmhg = 713.0;
    assert!(RespiratoryModel::new(parameters(), invalid_initial).is_err());
    let mut bad_parameters = parameters();
    bad_parameters.blood_volume_l = 0.0;
    assert!(RespiratoryModel::new(bad_parameters, state()).is_err());
}

#[test]
fn exchange_efficiency_affects_arterial_oxygen() {
    let mut low = parameters();
    low.exchange_efficiency = 0.1;
    let mut high = parameters();
    high.exchange_efficiency = 0.9;
    let low = RespiratoryModel::new(low, state())
        .unwrap()
        .advance(Duration::from_millis(10), &controls())
        .unwrap()
        .arterial_blood_gas
        .unwrap();
    let high = RespiratoryModel::new(high, state())
        .unwrap()
        .advance(Duration::from_millis(10), &controls())
        .unwrap()
        .arterial_blood_gas
        .unwrap();
    assert!(high.oxygen_content.value > low.oxygen_content.value);
}

#[test]
fn closed_loop_accounts_for_metabolic_gas_fluxes() {
    let mut model = RespiratoryModel::new(parameters(), state()).unwrap();
    let mut input = controls();
    input.frequency_bpm = 0.0;
    let totals = |model: &RespiratoryModel| {
        let output = model.output();
        (
            output.alveolar_o2_mmhg * parameters().alveolar_volume_l / 19.341
                + output.mixed_venous_blood_gas.oxygen_content.value * parameters().blood_volume_l,
            output.alveolar_co2_mmhg * parameters().alveolar_volume_l / 19.341
                + output.mixed_venous_blood_gas.carbon_dioxide_content.value
                    * parameters().blood_volume_l,
        )
    };
    let before = totals(&model);
    run(&mut model, &input, 1_000, 10);
    let after = totals(&model);
    assert!((before.0 - after.0 - input.oxygen_consumption_mmol_min / 6.0).abs() < 1e-8);
    assert!((after.1 - before.1 - input.co2_production_mmol_min / 6.0).abs() < 1e-8);
}

#[test]
fn representative_timestep_refinement_agrees() {
    for breath_resolved in [false, true] {
        let mut initial = RespiratoryModel::new(parameters(), state()).unwrap();
        initial.set_breath_resolved_ventilation(breath_resolved);
        let mut fine = initial.clone();
        let mut coarse = initial;
        run(&mut fine, &controls(), 10_000, 1);
        run(&mut coarse, &controls(), 1_000, 10);
        let fine = fine.output();
        let coarse = coarse.output();
        assert!((fine.alveolar_o2_mmhg - coarse.alveolar_o2_mmhg).abs() < 0.05);
        assert!((fine.alveolar_co2_mmhg - coarse.alveolar_co2_mmhg).abs() < 0.05);
        assert!(
            (fine.mixed_venous_blood_gas.oxygen_content.value
                - coarse.mixed_venous_blood_gas.oxygen_content.value)
                .abs()
                < 0.01
        );
    }
}

#[test]
fn changing_breathing_drive_preserves_phase_and_measures_completed_intervals() {
    let mut model = RespiratoryModel::new(parameters(), state()).unwrap();
    let mut input = controls();
    run(&mut model, &input, 750, 10);
    assert_eq!(model.output().completed_breaths, 1);
    assert!(model.output().last_breath_rate_bpm.is_none());
    input.frequency_bpm = 24.0;
    run(&mut model, &input, 125, 10);
    assert_eq!(model.output().completed_breaths, 2);
    assert!((model.output().last_breath_rate_bpm.unwrap() - 16.0).abs() < 1e-8);
    run(&mut model, &input, 250, 10);
    assert!((model.output().last_breath_rate_bpm.unwrap() - 24.0).abs() < 1e-8);
    input.frequency_bpm = 0.0;
    run(&mut model, &input, 100, 10);
    assert_eq!(model.output().completed_breaths, 3);
}

#[test]
fn metabolism_cannot_consume_more_oxygen_than_the_reservoir_contains() {
    let mut initial = state();
    initial.blood_o2_mmol_l = 1.0;
    let mut model = RespiratoryModel::new(parameters(), initial).unwrap();
    let mut input = controls();
    input.frequency_bpm = 0.0;
    input.pulmonary_flow_l_min = 0.0;
    input.oxygen_consumption_mmol_min = 30.0;
    run(&mut model, &input, 2_000, 10);
    let blood = model.output().mixed_venous_blood_gas;
    assert!(blood.oxygen_content.value < 1e-12);
    let produced_co2 = (blood.carbon_dioxide_content.value - initial.blood_co2_mmol_l)
        * parameters().blood_volume_l;
    assert!((produced_co2 - input.co2_production_mmol_min / 6.0).abs() < 1e-8);
}

#[test]
fn breath_resolved_ventilation_washes_in_on_inspiration_and_preserves_full_breath_volume() {
    let mut input = controls();
    input.pulmonary_flow_l_min = 0.0;
    input.oxygen_consumption_mmol_min = 0.0;
    input.co2_production_mmol_min = 0.0;
    let mut averaged = RespiratoryModel::new(parameters(), state()).unwrap();
    let mut resolved = averaged.clone();
    resolved.set_breath_resolved_ventilation(true);
    let mut fine = resolved.clone();
    let inspired = resolved
        .advance(Duration::from_millis(1_750), &input)
        .unwrap();
    let expected = 40.0 * (-(input.tidal_volume_l - input.dead_space_l) / 3.0).exp();
    assert!((inspired.alveolar_co2_mmhg - expected).abs() < 1e-10);
    let expired = resolved
        .advance(Duration::from_millis(3_250), &input)
        .unwrap();
    assert_eq!(expired.alveolar_co2_mmhg, inspired.alveolar_co2_mmhg);
    // A large step spanning three additional breaths must ventilate three tidal volumes.
    resolved.advance(Duration::from_secs(15), &input).unwrap();
    averaged.advance(Duration::from_secs(20), &input).unwrap();
    run(&mut fine, &input, 2_000, 10);
    for other in [&averaged, &fine] {
        assert!(
            (resolved.output().alveolar_co2_mmhg - other.output().alveolar_co2_mmhg).abs() < 1e-9
        );
        assert!(
            (resolved.output().alveolar_o2_mmhg - other.output().alveolar_o2_mmhg).abs() < 1e-9
        );
    }
}

#[test]
fn breath_resolved_expiration_has_real_co2_recovery_and_preserves_atomic_errors() {
    let mut model = RespiratoryModel::new(parameters(), state()).unwrap();
    model.set_breath_resolved_ventilation(true);
    run(&mut model, &controls(), 175, 10);
    let inspired = model.output().alveolar_co2_mmhg;
    assert!(inspired < state().alveolar_co2_mmhg);
    run(&mut model, &controls(), 325, 10);
    assert!(model.output().alveolar_co2_mmhg > inspired + 1.0);
    let before = model.clone();
    let mut invalid = controls();
    invalid.frequency_bpm = f64::NAN;
    assert!(model.advance(Duration::from_millis(10), &invalid).is_err());
    assert_eq!(model, before);
    model.set_breath_resolved_ventilation(false);
    assert_eq!(model.output(), before.output());
}
