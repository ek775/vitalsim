use vitalsim::physiology::{
    BaroreflexParameters, Patient, PatientControls, PatientParameters, RespiratoryControls,
    acquisition::{EcgAcquisitionParameters, EcgDevice, EcgMode},
    cardiac::{
        CardiacControls, CardiacModel, EcgModelParameters, Rhythm, VentricularSource,
        ecg::TorsoModel,
    },
    circulation::{CirculationModel, HemodynamicParameters, HemodynamicState},
    respiratory::{GasModelParameters, GasModelState},
    stochastic::RandomSeed,
    variability::PatientVariabilityParameters,
};

fn parameters(rhythm: Rhythm) -> PatientParameters {
    PatientParameters {
        cardiac: rhythm.parameters(),
        circulation: HemodynamicParameters {
            arterial_compliance_l_mmhg: 0.015,
            venous_compliance_l_mmhg: 0.2,
            arterial_unstressed_volume_l: 0.3,
            venous_unstressed_volume_l: 2.4,
            systemic_resistance_mmhg_min_l: 18.0,
            stroke_volume_l: 0.07,
        },
        circulation_initial: HemodynamicState {
            arterial_volume_l: 1.8,
            venous_volume_l: 3.2,
        },
        respiratory: GasModelParameters {
            alveolar_volume_l: 3.0,
            blood_volume_l: 5.0,
            dry_gas_pressure_mmhg: 713.0,
            hemoglobin_mmol_l: 2.3,
            oxygen_p50_mmhg: 26.8,
            oxygen_hill_coefficient: 2.7,
            co2_capacity_mmol_l_mmhg: 0.5,
            exchange_efficiency: 0.9,
        },
        respiratory_initial: GasModelState {
            alveolar_o2_mmhg: 100.0,
            alveolar_co2_mmhg: 40.0,
            blood_o2_mmol_l: 7.0,
            blood_co2_mmol_l: 23.0,
        },
    }
}

fn controls() -> PatientControls {
    PatientControls {
        autonomic: CardiacControls {
            sympathetic: 0.3,
            parasympathetic: 0.3,
        },
        baroreflex: None,
        respiratory: RespiratoryControls {
            frequency_bpm: 12.0,
            tidal_volume_l: 0.5,
            dead_space_l: 0.15,
            inspired_o2_fraction: 0.21,
            inspired_co2_fraction: 0.0,
            oxygen_consumption_mmol_min: 10.0,
            co2_production_mmol_min: 8.0,
        },
    }
}

#[test]
fn rhythm_presets_generate_the_expected_event_sources_and_rates() {
    for (rhythm, atrial, ventricular, rate, source) in [
        (
            Rhythm::NormalSinus,
            true,
            true,
            75.0,
            Some(VentricularSource::ConductedAtrial),
        ),
        (
            Rhythm::SinusBradycardia,
            true,
            true,
            45.0,
            Some(VentricularSource::ConductedAtrial),
        ),
        (
            Rhythm::SinusTachycardia,
            true,
            true,
            130.0,
            Some(VentricularSource::ConductedAtrial),
        ),
        (
            Rhythm::JunctionalEscape,
            false,
            true,
            45.0,
            Some(VentricularSource::JunctionalEscape),
        ),
        (
            Rhythm::CompleteAvBlock,
            true,
            true,
            45.0,
            Some(VentricularSource::JunctionalEscape),
        ),
        (Rhythm::Asystole, false, false, 0.0, None),
    ] {
        let mut model = CardiacModel::new(rhythm.parameters()).unwrap();
        let mut source_count = 0;
        for _ in 0..15_000 {
            let output = model.advance(controls().autonomic).unwrap();
            if output.ventricular_activation {
                assert_eq!(output.ventricular_source, source, "{rhythm:?}");
                source_count += 1;
            } else {
                assert_eq!(output.ventricular_source, None);
            }
        }
        let output = model.output();
        assert_eq!(output.atrial_activations > 0, atrial, "{rhythm:?}");
        assert_eq!(
            output.ventricular_activations > 0,
            ventricular,
            "{rhythm:?}"
        );
        assert_eq!(output.ventricular_activations, source_count);
        if ventricular {
            assert!(
                (output.last_ventricular_rate_bpm.unwrap() - rate).abs() < 0.01,
                "{rhythm:?}: {output:?}"
            );
        } else {
            assert_eq!(output.last_ventricular_rate_bpm, None);
        }
    }
}

#[test]
fn instructor_rhythm_names_parse_without_falling_back() {
    for rhythm in Rhythm::ALL {
        assert_eq!(rhythm.name().parse::<Rhythm>().unwrap(), rhythm);
    }
    assert_eq!(
        " sinus_TACHYCARDIA ".parse::<Rhythm>().unwrap(),
        Rhythm::SinusTachycardia
    );
    assert_eq!(
        "complete-av-block".parse::<Rhythm>().unwrap(),
        Rhythm::CompleteAvBlock
    );
    assert!("invented arrhythmia".parse::<Rhythm>().is_err());
    assert!("".parse::<Rhythm>().is_err());
}

#[test]
fn sinus_ventricular_activation_follows_atrial_activation_after_av_delay() {
    let mut model = CardiacModel::new(Rhythm::NormalSinus.parameters()).unwrap();
    let mut atrial_step = None;
    for tick in 1..=1_000 {
        let output = model.advance(controls().autonomic).unwrap();
        if output.atrial_activation {
            atrial_step = Some(tick);
        }
        if output.ventricular_activation {
            assert_eq!(
                output.ventricular_source,
                Some(VentricularSource::ConductedAtrial)
            );
            assert_eq!(tick - atrial_step.unwrap(), 150);
            return;
        }
    }
    panic!("expected ventricular activation");
}

#[test]
fn av_refractory_period_blocks_rapid_atrial_input() {
    let mut p = Rhythm::SinusTachycardia.parameters();
    p.av_refractory_ms = 700.0;
    p.av_escape_rate_bpm = 0.0;
    let mut model = CardiacModel::new(p).unwrap();
    for _ in 0..10_000 {
        model.advance(controls().autonomic).unwrap();
    }
    let output = model.output();
    assert!(output.atrial_activations > output.ventricular_activations);
    assert!((output.last_ventricular_rate_bpm.unwrap() - 65.0).abs() < 0.01);
}

#[test]
fn circulation_conserves_blood_volume_and_reports_completed_cycles() {
    let p = parameters(Rhythm::NormalSinus);
    let mut model = CirculationModel::new(p.circulation, p.circulation_initial).unwrap();
    for i in 0..30_000 {
        let beat = i % 800 == 0;
        let output = model.advance(beat).unwrap();
        assert!((output.arterial_volume_l + output.venous_volume_l - 5.0).abs() < 1e-10);
        assert!(output.systemic_flow_l_min >= 0.0);
        if i == 0 {
            assert_eq!(output.systolic_mmhg, None);
        }
    }
    let output = model.output();
    assert!(output.systolic_mmhg.unwrap() > output.diastolic_mmhg.unwrap());
    assert!(output.systemic_flow_l_min > 0.0);
    assert!((output.cardiac_output_l_min.unwrap() - 5.25).abs() < 0.5);
}

#[test]
fn integrated_patient_couples_ejection_gas_exchange_and_arrest() {
    let mut patient = Patient::new(parameters(Rhythm::NormalSinus), controls()).unwrap();
    let initial = patient.output();
    assert!(initial.respiratory.arterial_blood_gas.is_none());
    for _ in 0..15_000 {
        patient.try_sample().unwrap();
    }
    let running = patient.output();
    assert_eq!(running.elapsed.as_millis(), 15_000);
    assert_eq!(running.cardiac.elapsed, running.circulation.elapsed);
    assert_eq!(running.cardiac.elapsed, running.respiratory.elapsed);
    assert!(running.cardiac.ventricular_activations > 10);
    assert!(running.respiratory.arterial_blood_gas.is_some());
    assert_ne!(
        running
            .respiratory
            .mixed_venous_blood_gas
            .oxygen_content
            .value,
        initial
            .respiratory
            .mixed_venous_blood_gas
            .oxygen_content
            .value
    );
    patient.set_rhythm(Rhythm::Asystole).unwrap();
    let count = patient.output().cardiac.ventricular_activations;
    let start_pressure = patient.output().circulation.arterial_pressure_mmhg;
    for _ in 0..30_000 {
        patient.try_sample().unwrap();
    }
    let arrested = patient.output();
    assert_eq!(arrested.cardiac.ventricular_activations, count);
    assert!(arrested.circulation.arterial_pressure_mmhg < start_pressure);
    assert!(arrested.circulation.systemic_flow_l_min < running.circulation.systemic_flow_l_min);
    assert!(
        arrested.circulation.cardiac_output_l_min.unwrap()
            < running.circulation.cardiac_output_l_min.unwrap() * 0.01
    );
    assert!(
        arrested
            .respiratory
            .mixed_venous_blood_gas
            .oxygen_content
            .value
            < running
                .respiratory
                .mixed_venous_blood_gas
                .oxygen_content
                .value
    );
}

#[test]
fn baroreflex_changes_autonomic_drive_in_response_to_pressure() {
    let mut control = controls();
    control.baroreflex = Some(BaroreflexParameters {
        target_pressure_mmhg: 150.0,
        gain_per_mmhg: 0.01,
        time_constant_s: 1.0,
    });
    let mut reflex = Patient::new(parameters(Rhythm::NormalSinus), control).unwrap();
    let mut no_reflex = Patient::new(parameters(Rhythm::NormalSinus), controls()).unwrap();
    for _ in 0..10_000 {
        reflex.try_sample().unwrap();
        no_reflex.try_sample().unwrap();
    }
    assert!(reflex.output().autonomic.sympathetic > 0.3);
    assert!(reflex.output().autonomic.parasympathetic < 0.3);
    assert!(
        reflex.output().cardiac.atrial_activations > no_reflex.output().cardiac.atrial_activations
    );
}

#[test]
fn invalid_controls_and_pacing_changes_are_atomic() {
    let mut patient = Patient::new(parameters(Rhythm::NormalSinus), controls()).unwrap();
    let before = patient.clone();
    let mut bad = controls();
    bad.respiratory.inspired_o2_fraction = 1.1;
    assert!(patient.set_controls(bad).is_err());
    assert_eq!(patient, before);
    let mut bad_pacing = Rhythm::NormalSinus.parameters();
    bad_pacing.av_delay_ms = f64::NAN;
    assert!(patient.set_pacing_parameters(bad_pacing).is_err());
    assert_eq!(patient, before);
    let mut bad_hemodynamics = parameters(Rhythm::NormalSinus).circulation;
    bad_hemodynamics.arterial_compliance_l_mmhg = 0.0;
    assert!(
        patient
            .set_hemodynamic_parameters(bad_hemodynamics)
            .is_err()
    );
    assert_eq!(patient, before);
    let mut p = parameters(Rhythm::NormalSinus);
    p.respiratory.blood_volume_l = 4.0;
    assert!(Patient::new(p, controls()).is_err());
    let mut p = parameters(Rhythm::NormalSinus);
    p.circulation.systemic_resistance_mmhg_min_l = 0.0;
    assert!(Patient::new(p, controls()).is_err());
}

#[test]
fn numerical_error_in_circulation_does_not_partially_advance_patient() {
    let mut p = parameters(Rhythm::NormalSinus);
    p.circulation.systemic_resistance_mmhg_min_l = 1e-320;
    let mut patient = Patient::new(p, controls()).unwrap();
    let before = patient.clone();
    assert!(patient.try_sample().is_err());
    assert_eq!(patient, before);
}

#[test]
fn patient_ecg_matches_public_cardiac_driven_updates() {
    let mut patient = Patient::new(parameters(Rhythm::NormalSinus), controls()).unwrap();
    let mut ecg = patient.ecg().clone();
    for rhythm in [
        Rhythm::NormalSinus,
        Rhythm::VentricularFibrillation,
        Rhythm::DualChamberPaced,
    ] {
        patient.set_rhythm(rhythm).unwrap();
        for _ in 0..1_000 {
            let output = patient.try_sample().unwrap();
            assert_eq!(output.ecg, ecg.advance_cardiac(output.cardiac).unwrap());
        }
        assert_eq!(patient.ecg(), &ecg);
    }
}

#[test]
fn patient_waveforms_follow_pacing_events_and_decay_after_arrest() {
    for rhythm in [
        Rhythm::NormalSinus,
        Rhythm::JunctionalEscape,
        Rhythm::Asystole,
    ] {
        let mut patient = Patient::new(parameters(rhythm), controls()).unwrap();
        let mut nonzero_samples = 0;
        for _ in 0..2_000 {
            let output = patient.try_sample().unwrap();
            assert_eq!(output.ecg.elapsed, output.elapsed);
            if output.ecg.leads_mv.iter().any(|value| value.abs() > 1e-6) {
                nonzero_samples += 1;
            }
        }
        assert_eq!(nonzero_samples > 0, rhythm != Rhythm::Asystole);
        let activations = patient.ecg().last_activations();
        assert_eq!(activations[0][0].is_some(), rhythm == Rhythm::NormalSinus);
        assert_eq!(activations[2][0].is_some(), rhythm != Rhythm::Asystole);
        patient.set_rhythm(Rhythm::Asystole).unwrap();
        for _ in 0..600 {
            patient.try_sample().unwrap();
        }
        assert!(
            patient
                .output()
                .ecg
                .leads_mv
                .iter()
                .all(|value| *value == 0.0)
        );
    }
}

#[test]
fn ecg_capture_changes_and_failed_acquisition_preserve_patient_state() {
    let mut patient = Patient::new(parameters(Rhythm::NormalSinus), controls()).unwrap();
    let before = patient.clone();
    let torso = TorsoModel {
        conductivity_s_m: -1.0,
        ..TorsoModel::default()
    };
    assert!(patient.set_ecg_torso(torso).is_err());
    assert_eq!(patient, before);

    let mut ecg = EcgModelParameters::default();
    ecg.strands.truncate(1);
    ecg.strands[0].cross_section_m2 = 1e307;
    let mut patient =
        Patient::new_with_ecg(parameters(Rhythm::NormalSinus), controls(), ecg).unwrap();
    for _ in 0..795 {
        patient.try_sample().unwrap();
    }
    let acquisition =
        EcgAcquisitionParameters::for_device(EcgDevice::Lifepak35, EcgMode::ArchivedRhythm);
    let mut failed = false;
    for _ in 0..20 {
        let before = patient.clone();
        if patient.try_acquire(acquisition).is_err() {
            assert_eq!(patient, before);
            failed = true;
            break;
        }
    }
    assert!(failed, "extreme source strength must fail acquisition");

    let mut failed = false;
    for _ in 0..20 {
        let before = patient.clone();
        if patient.try_sample().is_err() {
            assert_eq!(patient, before);
            failed = true;
            break;
        }
    }
    assert!(failed, "extreme source strength must fail sampling");
}

#[test]
fn pulseless_presets_do_not_convert_electrical_activity_into_ejection() {
    for rhythm in [
        Rhythm::PulselessElectricalActivity,
        Rhythm::PulselessVentricularTachycardia,
        Rhythm::VentricularFibrillation,
        Rhythm::FineVentricularFibrillation,
        Rhythm::VentricularFlutter,
    ] {
        let mut patient = Patient::new(parameters(rhythm), controls()).unwrap();
        let mut energy = 0.0;
        for _ in 0..2_500 {
            let output = patient.try_sample().unwrap();
            assert!(!output.cardiac.effective_ejection);
            assert_eq!(output.circulation.ejected_volume_l, 0.0);
            assert_eq!(output.circulation.cardiac_output_l_min, None);
            energy += output
                .ecg
                .leads_mv
                .iter()
                .map(|value| value * value)
                .sum::<f64>();
        }
        assert!(energy > 0.0, "{rhythm:?}");
        if matches!(
            rhythm,
            Rhythm::PulselessElectricalActivity | Rhythm::PulselessVentricularTachycardia
        ) {
            assert!(patient.output().cardiac.ventricular_activations > 0);
        }
    }
}

#[test]
fn ejection_is_limited_by_the_available_venous_volume() {
    let mut p = parameters(Rhythm::NormalSinus);
    p.circulation.stroke_volume_l = 10.0;
    let mut circulation = CirculationModel::new(p.circulation, p.circulation_initial).unwrap();
    let output = circulation.advance(true).unwrap();
    assert_eq!(output.venous_volume_l, 0.0);
    assert!(output.ejected_volume_l > 3.2);
    assert!((output.arterial_volume_l + output.venous_volume_l - 5.0).abs() < 1e-12);
}

#[test]
fn acquisition_cadences_preserve_solver_state_and_inter_sample_events() {
    for rate in [125, 250, 500] {
        let mut p = parameters(Rhythm::NormalSinus);
        p.cardiac.av_delay_ms = 150.25;
        let mut patient = Patient::new(p, controls()).unwrap();
        let mut reference = patient.clone();
        let mut acquisition =
            EcgAcquisitionParameters::for_device(EcgDevice::Lifepak35, EcgMode::ArchivedRhythm);
        acquisition.sample_rate_hz = rate;
        let mut atrial = 0;
        let mut ventricular = 0;
        let mut between_boundaries = false;
        for sample in 1..=rate * 2 {
            let acquired = patient.try_acquire(acquisition).unwrap();
            for _ in 0..1_000 / rate {
                reference.try_sample().unwrap();
            }
            assert_eq!(acquired.parameters, acquisition);
            assert_eq!(acquired.output, reference.output());
            assert_eq!(
                acquired.output.elapsed.as_millis(),
                u128::from(sample * (1_000 / rate))
            );
            atrial += acquired.atrial_activations;
            ventricular += acquired.ventricular_activations;
            between_boundaries |= acquired.ventricular_activations > 0
                && !acquired.output.cardiac.ventricular_activation;
        }
        assert_eq!(patient, reference);
        assert_eq!(atrial, patient.output().cardiac.atrial_activations);
        assert_eq!(
            ventricular,
            patient.output().cardiac.ventricular_activations
        );
        assert!(between_boundaries);
        assert_eq!(patient.output().elapsed.as_secs(), 2);
    }
}

#[test]
fn acquisition_rejects_invalid_rates_and_bands_without_advancing() {
    let mut patient = Patient::new(parameters(Rhythm::NormalSinus), controls()).unwrap();
    let before = patient.clone();
    let valid = EcgAcquisitionParameters::for_device(EcgDevice::Zoll, EcgMode::ArchivedRhythm);
    for rate in [0, 100, 333, 1_000, u32::MAX] {
        let mut invalid = valid;
        invalid.sample_rate_hz = rate;
        assert!(patient.try_acquire(invalid).is_err());
        assert_eq!(patient, before);
    }
    for (low, high) in [
        (f64::NAN, 40.0),
        (0.5, f64::INFINITY),
        (0.0, 40.0),
        (-0.5, 40.0),
        (40.0, 40.0),
        (50.0, 40.0),
        (0.5, 125.0),
        (0.05, 150.0),
    ] {
        let mut invalid = valid;
        invalid.low_cutoff_hz = low;
        invalid.high_cutoff_hz = high;
        assert!(patient.try_acquire(invalid).is_err());
        assert_eq!(patient, before);
    }
    let mut p = parameters(Rhythm::NormalSinus);
    p.circulation.systemic_resistance_mmhg_min_l = 1e-320;
    let mut patient = Patient::new(p, controls()).unwrap();
    let before = patient.clone();
    assert!(patient.try_acquire(valid).is_err());
    assert_eq!(patient, before);
}

#[test]
fn arrhythmia_waveforms_are_independent_of_acquisition_cadence() {
    let acquisition =
        EcgAcquisitionParameters::for_device(EcgDevice::Lifepak35, EcgMode::ArchivedRhythm);
    for rhythm in [
        Rhythm::AtrialFibrillationRapid,
        Rhythm::VentricularFibrillation,
        Rhythm::TorsadesDePointes,
        Rhythm::VentricularBigeminy,
    ] {
        let mut patient = Patient::new(parameters(rhythm), controls()).unwrap();
        let mut reference = patient.clone();
        for _ in 0..250 {
            let acquired = patient.try_acquire(acquisition).unwrap();
            for _ in 0..8 {
                reference.try_sample().unwrap();
            }
            assert_eq!(acquired.output, reference.output());
        }
        assert_eq!(patient, reference);
    }
}

#[test]
fn device_acquisition_modes_support_diagnostic_and_archive_variants() {
    for device in [EcgDevice::Lifepak35, EcgDevice::Zoll] {
        for mode in [
            EcgMode::Diagnostic,
            EcgMode::DiagnosticFiltered,
            EcgMode::ArchivedRhythm,
            EcgMode::ArchivedRhythmLimited,
            EcgMode::Pads,
        ] {
            let mut patient = Patient::new(parameters(Rhythm::NormalSinus), controls()).unwrap();
            let acquisition = EcgAcquisitionParameters::for_device(device, mode);
            let acquired = patient.try_acquire(acquisition).unwrap();
            assert_eq!(
                acquired.output.elapsed,
                acquisition.sample_period().unwrap()
            );
        }
    }
    let mut variant = EcgAcquisitionParameters::for_device(EcgDevice::Zoll, EcgMode::Pads);
    variant.sample_rate_hz = 500;
    variant.high_cutoff_hz = 40.0;
    let mut patient = Patient::new(parameters(Rhythm::NormalSinus), controls()).unwrap();
    assert_eq!(
        patient
            .try_acquire(variant)
            .unwrap()
            .output
            .elapsed
            .as_millis(),
        2
    );
}

#[test]
fn ejection_strength_changes_hemodynamics_without_changing_blood_volume() {
    let mut patient = Patient::new(parameters(Rhythm::NormalSinus), controls()).unwrap();
    for _ in 0..15_000 {
        patient.try_sample().unwrap();
    }
    let initial = patient.output();
    let mut reference = patient.clone();
    let mut hemodynamics = patient.circulation().parameters();
    hemodynamics.stroke_volume_l = 0.0;
    patient.set_hemodynamic_parameters(hemodynamics).unwrap();
    assert_eq!(patient.output().circulation.systolic_mmhg, None);
    for _ in 0..20_000 {
        patient.try_sample().unwrap();
        reference.try_sample().unwrap();
    }
    let reduced = patient.output();
    assert!(reduced.cardiac.ventricular_activations > initial.cardiac.ventricular_activations);
    assert!(
        reduced.circulation.arterial_pressure_mmhg < initial.circulation.arterial_pressure_mmhg
    );
    assert!(reduced.circulation.systemic_flow_l_min < initial.circulation.systemic_flow_l_min);
    assert!(
        (reduced.circulation.arterial_volume_l + reduced.circulation.venous_volume_l - 5.0).abs()
            < 1e-10
    );
    assert!(
        reduced
            .respiratory
            .mixed_venous_blood_gas
            .oxygen_content
            .value
            < reference
                .output()
                .respiratory
                .mixed_venous_blood_gas
                .oxygen_content
                .value
    );
}

fn constant_variability() -> PatientVariabilityParameters {
    let mut parameters = PatientVariabilityParameters::default();
    parameters.autonomic_balance.standard_deviation = 0.0;
    parameters.stroke_volume_factor.standard_deviation = 0.0;
    parameters.respiratory_rate_factor.standard_deviation = 0.0;
    parameters.tidal_volume_factor.standard_deviation = 0.0;
    parameters.respiratory_sinus_arrhythmia = 0.0;
    parameters
}

#[test]
fn identity_variability_preserves_deterministic_outputs_and_can_be_disabled() {
    let mut reference = Patient::new(parameters(Rhythm::NormalSinus), controls()).unwrap();
    let mut patient = reference.clone();
    patient
        .set_variability(RandomSeed(42), constant_variability())
        .unwrap();
    for _ in 0..2_000 {
        assert_eq!(
            patient.try_sample().unwrap(),
            reference.try_sample().unwrap()
        );
    }
    let before = patient.output();
    patient.disable_variability();
    assert_eq!(patient.output(), before);
    assert!(patient.variability().is_none());
    assert_eq!(patient, reference);
}

#[test]
fn seeded_variability_replays_and_changes_coupled_physiology_within_bounds() {
    let mut patient = Patient::new(parameters(Rhythm::NormalSinus), controls()).unwrap();
    let mut replay = patient.clone();
    let mut other = patient.clone();
    let distributions = PatientVariabilityParameters::default();
    patient
        .set_variability(RandomSeed(42), distributions)
        .unwrap();
    replay
        .set_variability(RandomSeed(42), distributions)
        .unwrap();
    other
        .set_variability(RandomSeed(43), distributions)
        .unwrap();
    let initial_parameters = patient.circulation().parameters();
    let mut strokes = Vec::new();
    let mut rates = Vec::new();
    for _ in 0..8_000 {
        let output = patient.try_sample().unwrap();
        assert_eq!(output, replay.try_sample().unwrap());
        other.try_sample().unwrap();
        let variation = patient.variability().unwrap();
        assert!((0.85..=1.15).contains(&variation.stroke_volume_factor));
        assert!((0.85..=1.15).contains(&variation.respiratory_rate_factor));
        assert!((0.8..=1.2).contains(&variation.tidal_volume_factor));
        assert!(variation.autonomic_balance.abs() <= 0.1);
        assert!(
            (output.circulation.arterial_volume_l + output.circulation.venous_volume_l - 5.0).abs()
                < 1e-10
        );
        if output.cardiac.effective_ejection {
            strokes.push(output.circulation.ejected_volume_l);
            assert!(
                (output.circulation.ejected_volume_l - 0.07 * variation.stroke_volume_factor).abs()
                    < 1e-12
            );
            if let Some(rate) = output.cardiac.last_ventricular_rate_bpm {
                rates.push(rate);
            }
        }
    }
    assert_eq!(patient, replay);
    assert_ne!(patient.output(), other.output());
    assert_ne!(patient.variability(), other.variability());
    assert!(strokes.windows(2).any(|pair| pair[0] != pair[1]));
    assert!(
        rates
            .windows(2)
            .any(|pair| (pair[0] - pair[1]).abs() > 0.01)
    );
    assert_eq!(patient.circulation().parameters(), initial_parameters);
    assert!(patient.output().circulation.systolic_mmhg.is_some());
}

#[test]
fn stochastic_acquisition_preserves_random_history_at_every_supported_cadence() {
    for rate in [125, 250, 500] {
        let mut patient = Patient::new(parameters(Rhythm::NormalSinus), controls()).unwrap();
        patient
            .set_variability(RandomSeed(7), PatientVariabilityParameters::default())
            .unwrap();
        patient.set_breath_resolved_ventilation(true);
        let mut reference = patient.clone();
        let mut acquisition =
            EcgAcquisitionParameters::for_device(EcgDevice::Zoll, EcgMode::ArchivedRhythm);
        acquisition.sample_rate_hz = rate;
        for _ in 0..rate * 2 {
            let acquired = patient.try_acquire(acquisition).unwrap();
            for _ in 0..1_000 / rate {
                reference.try_sample().unwrap();
            }
            assert_eq!(acquired.output, reference.output());
        }
        assert_eq!(patient, reference);
    }
}

#[test]
fn changing_respiratory_statistics_does_not_consume_cardiac_or_circulatory_randomness() {
    let mut a = Patient::new(parameters(Rhythm::NormalSinus), controls()).unwrap();
    let mut b = a.clone();
    let mut distributions = PatientVariabilityParameters {
        respiratory_sinus_arrhythmia: 0.0,
        ..PatientVariabilityParameters::default()
    };
    a.set_variability(RandomSeed(13), distributions).unwrap();
    distributions.respiratory_rate_factor.standard_deviation = 0.0;
    distributions.tidal_volume_factor.standard_deviation = 0.0;
    b.set_variability(RandomSeed(13), distributions).unwrap();
    for _ in 0..3_000 {
        let a_output = a.try_sample().unwrap();
        let b_output = b.try_sample().unwrap();
        assert_eq!(a_output.autonomic, b_output.autonomic);
        assert_eq!(a_output.cardiac, b_output.cardiac);
        assert_eq!(a_output.ecg, b_output.ecg);
        assert_eq!(a_output.circulation, b_output.circulation);
    }
    assert_ne!(a.variability(), b.variability());
    assert_ne!(a.output().respiratory, b.output().respiratory);
}

#[test]
fn respiratory_sinus_modulation_tracks_breath_phase_and_stops_during_apnea() {
    let mut slow = Patient::new(parameters(Rhythm::NormalSinus), controls()).unwrap();
    let mut fast_controls = controls();
    fast_controls.respiratory.frequency_bpm = 24.0;
    let mut fast = Patient::new(parameters(Rhythm::NormalSinus), fast_controls).unwrap();
    let distributions = PatientVariabilityParameters {
        respiratory_sinus_arrhythmia: 0.05,
        ..constant_variability()
    };
    slow.set_variability(RandomSeed(1), distributions).unwrap();
    fast.set_variability(RandomSeed(1), distributions).unwrap();
    for _ in 0..1_251 {
        slow.try_sample().unwrap();
    }
    for _ in 0..626 {
        fast.try_sample().unwrap();
    }
    for patient in [&slow, &fast] {
        assert!((patient.output().autonomic.sympathetic - 0.35).abs() < 1e-10);
        assert!((patient.output().autonomic.parasympathetic - 0.25).abs() < 1e-10);
    }
    let mut apnea = controls();
    apnea.respiratory.frequency_bpm = 0.0;
    slow.set_controls(apnea).unwrap();
    assert_eq!(slow.try_sample().unwrap().autonomic, controls().autonomic);
}

#[test]
fn respiratory_sinus_modulation_speeds_actual_beats_on_inspiration() {
    let mut patient = Patient::new(parameters(Rhythm::NormalSinus), controls()).unwrap();
    patient
        .set_variability(
            RandomSeed(1),
            PatientVariabilityParameters {
                respiratory_sinus_arrhythmia: 0.05,
                ..constant_variability()
            },
        )
        .unwrap();
    let mut inspiratory_rates = Vec::new();
    let mut expiratory_rates = Vec::new();
    for _ in 0..30_000 {
        let output = patient.try_sample().unwrap();
        if output.cardiac.ventricular_activation
            && let Some(rate) = output.cardiac.last_ventricular_rate_bpm
        {
            let phase = patient.respiratory().breath_phase();
            if (0.15..0.40).contains(&phase) {
                inspiratory_rates.push(rate);
            } else if (0.65..0.90).contains(&phase) {
                expiratory_rates.push(rate);
            }
        }
    }
    assert!(inspiratory_rates.len() >= 5 && expiratory_rates.len() >= 5);
    let mean = |rates: &[f64]| rates.iter().sum::<f64>() / rates.len() as f64;
    let inspiratory = mean(&inspiratory_rates);
    let expiratory = mean(&expiratory_rates);
    assert!(
        inspiratory > expiratory + 2.0,
        "{inspiratory} vs {expiratory} bpm"
    );
}

#[test]
fn variability_cannot_restore_arrest_apnea_or_zero_stroke() {
    for rhythm in [
        Rhythm::Asystole,
        Rhythm::PulselessElectricalActivity,
        Rhythm::VentricularFibrillation,
        Rhythm::NormalSinus,
    ] {
        let mut p = parameters(rhythm);
        if rhythm == Rhythm::NormalSinus {
            p.circulation.stroke_volume_l = 0.0;
        }
        let mut input = controls();
        input.respiratory.frequency_bpm = 0.0;
        let mut patient = Patient::new(p, input).unwrap();
        patient
            .set_variability(RandomSeed(33), PatientVariabilityParameters::default())
            .unwrap();
        for _ in 0..2_000 {
            let output = patient.try_sample().unwrap();
            assert_eq!(output.circulation.ejected_volume_l, 0.0);
            assert_eq!(output.respiratory.completed_breaths, 0);
        }
    }
    let mut input = controls();
    input.respiratory.tidal_volume_l = input.respiratory.dead_space_l;
    input.respiratory.oxygen_consumption_mmol_min = 0.0;
    input.respiratory.co2_production_mmol_min = 0.0;
    let mut p = parameters(Rhythm::Asystole);
    p.respiratory.exchange_efficiency = 0.0;
    let mut patient = Patient::new(p, input).unwrap();
    patient
        .set_variability(RandomSeed(33), PatientVariabilityParameters::default())
        .unwrap();
    for _ in 0..1_000 {
        let output = patient.try_sample().unwrap();
        assert!((output.respiratory.alveolar_o2_mmhg - 100.0).abs() < 1e-10);
        assert!((output.respiratory.alveolar_co2_mmhg - 40.0).abs() < 1e-10);
    }
    input.respiratory.tidal_volume_l = 1.0;
    input.respiratory.dead_space_l = 0.1;
    patient.set_controls(input).unwrap();
    let mut tiny_volume = constant_variability();
    tiny_volume.tidal_volume_factor.mean = 1e-300;
    tiny_volume.tidal_volume_factor.bounds.min = 1e-300;
    patient
        .set_variability(RandomSeed(33), tiny_volume)
        .unwrap();
    let output = patient.try_sample().unwrap();
    assert!((output.respiratory.alveolar_o2_mmhg - 100.0).abs() < 1e-10);
}

#[test]
fn invalid_variability_and_failed_ejections_preserve_process_and_rng_state() {
    let mut p = parameters(Rhythm::NormalSinus);
    p.circulation.stroke_volume_l = f64::MAX;
    let mut patient = Patient::new(p, controls()).unwrap();
    let mut distributions = PatientVariabilityParameters::default();
    distributions.stroke_volume_factor.mean = 2.0;
    distributions.stroke_volume_factor.bounds.min = 1.9;
    distributions.stroke_volume_factor.bounds.max = 2.1;
    patient
        .set_variability(RandomSeed(42), distributions)
        .unwrap();
    let before = patient.clone();
    for field in 0..6 {
        let mut invalid = distributions;
        match field {
            0 => invalid.autonomic_balance.standard_deviation = f64::NAN,
            1 => invalid.respiratory_rate_factor.bounds.min = -1.0,
            2 => invalid.tidal_volume_factor.correlation_time = std::time::Duration::ZERO,
            3 => invalid.stroke_volume_factor.bounds.min = -1.0,
            4 => invalid.respiratory_sinus_arrhythmia = f64::INFINITY,
            5 => invalid.autonomic_balance.bounds.max = 2.0,
            _ => unreachable!(),
        }
        assert!(patient.set_variability(RandomSeed(0), invalid).is_err());
        assert_eq!(patient, before);
    }
    let mut before_failure = None;
    for _ in 0..2_000 {
        let before = patient.clone();
        if let Err(error) = patient.try_sample() {
            assert_eq!(error.field, "stroke_volume_l");
            before_failure = Some(before);
            break;
        }
    }
    let mut reference = before_failure.expect("expected overflow after drawing a stroke factor");
    assert_eq!(patient, reference);
    let acquisition =
        EcgAcquisitionParameters::for_device(EcgDevice::Zoll, EcgMode::ArchivedRhythm);
    assert!(patient.try_acquire(acquisition).is_err());
    assert_eq!(patient, reference);
    let restored = parameters(Rhythm::NormalSinus).circulation;
    patient.set_hemodynamic_parameters(restored).unwrap();
    reference.set_hemodynamic_parameters(restored).unwrap();
    for _ in 0..1_000 {
        assert_eq!(
            patient.try_sample().unwrap(),
            reference.try_sample().unwrap()
        );
    }
    assert_eq!(patient, reference);
}
