use std::{f64::consts::PI, time::Duration};

use vitalsim::physiology::{
    cardiac::{
        AtrialSource, CardiacModel, EcgModel, EcgModelParameters, Rhythm, VentricularSource,
        ecg::{CurrentDipole, EcgSample, Electrode, Lead, TorsoModel},
        waveform::{
            ActivationTrigger, MAX_PENDING_WAVES_PER_STRAND, MAX_STRANDS, MyocardialStrand,
            STRAND_SITES,
        },
    },
    scenarios,
    stochastic::RandomSeed,
    variability::PatientVariabilityParameters,
};

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-10,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn excessive_geometry_and_pending_activation_history_are_rejected_atomically() {
    let mut parameters = strand_parameters();
    parameters.strands = vec![parameters.strands[0]; MAX_STRANDS + 1];
    assert_eq!(EcgModel::new(parameters).unwrap_err().field, "ecg_strands");

    let mut parameters = strand_parameters();
    parameters.strands[0].activation_delay_ms = 900.0;
    let mut model = EcgModel::new(parameters).unwrap();
    for _ in 0..MAX_PENDING_WAVES_PER_STRAND {
        model.advance(false, true).unwrap();
    }
    let before = model.clone();
    for _ in 0..100 {
        assert_eq!(
            model.advance(false, true).unwrap_err().field,
            "ecg_pending_wavefronts"
        );
        assert_eq!(model, before);
    }
    model.advance(false, false).unwrap();
}

#[test]
fn cardiac_driven_ecg_rolls_back_after_partial_step_failure() {
    let mut parameters = strand_parameters();
    parameters.strands[0].activation_delay_ms = 900.0;
    let mut atrial = parameters.strands[0];
    atrial.trigger = ActivationTrigger::Atrial;
    parameters.strands.insert(0, atrial);
    let mut model = EcgModel::new(parameters).unwrap();
    let mut cardiac = CardiacModel::new(Rhythm::NormalSinus.parameters())
        .unwrap()
        .output();
    cardiac.ventricular_activation = true;
    cardiac.ventricular_source = Some(VentricularSource::ConductedAtrial);
    for tick in 1..=MAX_PENDING_WAVES_PER_STRAND {
        cardiac.elapsed = Duration::from_millis(tick as u64);
        model.advance_cardiac(cardiac).unwrap();
    }
    let before = model.clone();
    cardiac.elapsed += Duration::from_millis(1);
    cardiac.atrial_activation = true;
    cardiac.atrial_source = Some(AtrialSource::Sinus);
    assert_eq!(
        model.advance_cardiac(cardiac).unwrap_err().field,
        "ecg_pending_wavefronts"
    );
    assert_eq!(model, before);
}

fn strand_parameters() -> EcgModelParameters {
    EcgModelParameters {
        torso: TorsoModel::default(),
        strands: vec![MyocardialStrand {
            trigger: ActivationTrigger::Ventricular,
            start_m: [0.0, 0.0, 0.0],
            end_m: [0.04, 0.0, 0.0],
            activation_delay_ms: 10.0,
            conduction_velocity_m_s: 1.0,
            cross_section_m2: 0.001,
            intracellular_conductivity_s_m: 0.2,
            action_potential_amplitude_mv: 110.0,
            resting_potential_gradient_mv: 0.0,
            action_potential_amplitude_gradient_mv: 0.0,
            upstroke_ms: 2.0,
            proximal_apd_ms: 300.0,
            distal_apd_ms: 200.0,
            repolarization_ms: 80.0,
        }],
    }
}

#[test]
fn normal_sinus_chest_st_segments_remain_near_the_tp_baseline() {
    for variability_enabled in [false, true] {
        let mut patient = scenarios::normal_sinus().unwrap();
        if variability_enabled {
            patient.set_breath_resolved_ventilation(true);
            patient
                .set_variability(
                    RandomSeed(42),
                    PatientVariabilityParameters::pronounced_respiratory(),
                )
                .unwrap();
        }
        let mut baseline = [0.0; 12];
        let mut last_atrial = None;
        let mut last_ventricular = None;
        let mut st_peaks = [0.0_f64; 12];
        let mut t_min = [0.0_f64; 12];
        let mut t_max = [0.0_f64; 12];
        let mut pr_peak = 0.0_f64;
        for _ in 0..3_200 {
            let sample = patient.try_sample().unwrap();
            if sample.cardiac.atrial_activation {
                last_atrial = Some(sample.elapsed);
            }
            if last_atrial.is_some_and(|activation| {
                (100..=145).contains(&(sample.elapsed - activation).as_millis())
            }) {
                for (voltage, reference) in sample.ecg.leads_mv.iter().zip(baseline) {
                    pr_peak = pr_peak.max((voltage - reference).abs());
                }
            }
            if sample.cardiac.ventricular_activation {
                last_ventricular = Some(sample.elapsed);
            }
            let Some(activation) = last_ventricular else {
                continue;
            };
            let age_ms = (sample.elapsed - activation).as_millis();
            if (400..=600).contains(&age_ms)
                && last_atrial.is_some_and(|activation| {
                    sample.elapsed - activation >= Duration::from_millis(240)
                })
            {
                baseline = sample.ecg.leads_mv;
            }
            for index in 0..12 {
                let voltage = sample.ecg.leads_mv[index] - baseline[index];
                // Default QRS has ended by 100 ms; ventricular recovery starts after 160 ms.
                if (100..=160).contains(&age_ms) && voltage.abs() > st_peaks[index].abs() {
                    st_peaks[index] = voltage;
                }
                if (161..=400).contains(&age_ms) {
                    t_min[index] = t_min[index].min(voltage);
                    t_max[index] = t_max[index].max(voltage);
                }
            }
        }
        assert!(patient.output().cardiac.ventricular_activations >= 3);
        assert!(
            st_peaks.iter().all(|value| value.abs() < 0.001),
            "{st_peaks:?}"
        );
        assert!(pr_peak < 0.001, "PR deviation: {pr_peak} mV");
        for lead in [
            Lead::I,
            Lead::II,
            Lead::V2,
            Lead::V3,
            Lead::V4,
            Lead::V5,
            Lead::V6,
        ] {
            let index = lead as usize;
            assert!(t_min[index] > -0.02, "{lead:?}: {t_min:?}");
            assert!(t_max[index] > 0.02, "{lead:?}: {t_max:?}");
        }
    }
}

#[test]
fn normal_sinus_qrs_has_no_coarse_spatial_stair_steps() {
    let mut model = EcgModel::new(EcgModelParameters::default()).unwrap();
    let mut qrs = Vec::new();
    for tick in 1..=260 {
        let sample = model.advance(tick == 1, tick == 151).unwrap();
        if (151..=251).contains(&tick) {
            qrs.push(sample.leads_mv);
        }
    }
    for lead in [Lead::III, Lead::Avl] {
        let index = lead as usize;
        let curvature_rms = (qrs
            .windows(3)
            .map(|samples| {
                (samples[0][index] - 2.0 * samples[1][index] + samples[2][index]).powi(2)
            })
            .sum::<f64>()
            / (qrs.len() - 2) as f64)
            .sqrt();
        assert!(curvature_rms < 0.008, "{lead:?}: {curvature_rms} mV/ms^2");
    }
}

#[test]
fn regional_voltage_gradients_create_projected_st_shifts_not_per_lead_offsets() {
    let record = |gradient| {
        let mut parameters = strand_parameters();
        parameters.strands[0].resting_potential_gradient_mv = 5.0;
        parameters.strands[0].action_potential_amplitude_gradient_mv = gradient;
        let mut model = EcgModel::new(parameters).unwrap();
        let resting = model.output();
        let mut plateau = resting;
        for tick in 1..=500 {
            let sample = model.advance(false, tick == 1).unwrap();
            if tick == 100 {
                plateau = sample;
                let projected = model
                    .parameters()
                    .torso
                    .capture(sample.elapsed, model.sources())
                    .unwrap();
                assert_eq!(sample, projected);
                close(
                    sample.leads_mv[Lead::II as usize],
                    sample.leads_mv[Lead::I as usize] + sample.leads_mv[Lead::III as usize],
                );
            }
        }
        for (recovered, original) in model.output().leads_mv.into_iter().zip(resting.leads_mv) {
            close(recovered, original);
        }
        std::array::from_fn::<_, 12, _>(|index| plateau.leads_mv[index] - resting.leads_mv[index])
    };
    let healthy = record(0.0);
    let positive = record(20.0);
    let negative = record(-20.0);
    assert!(positive.iter().any(|value| value.abs() > 0.001));
    for index in 0..12 {
        close(healthy[index], 0.0);
        close(positive[index], -negative[index]);
    }
}

#[test]
fn regional_voltage_gradients_reject_nonfinite_and_nonpositive_excursions() {
    for gradient in [f64::NAN, f64::INFINITY, -110.0, -200.0] {
        let mut parameters = strand_parameters();
        parameters.strands[0].action_potential_amplitude_gradient_mv = gradient;
        assert!(EcgModel::new(parameters).is_err());
    }
    let mut parameters = strand_parameters();
    parameters.strands[0].resting_potential_gradient_mv = f64::NAN;
    assert!(EcgModel::new(parameters).is_err());
}

#[test]
fn ten_electrode_potentials_produce_standard_leads_and_reject_common_mode() {
    let potentials = [1.0, 3.0, 5.0, 100.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0];
    let sample = EcgSample::from_electrodes(Duration::ZERO, potentials).unwrap();
    let expected = [
        2.0, 4.0, 2.0, -3.0, 0.0, 3.0, -6.0, -5.0, -4.0, -3.0, -2.0, -1.0,
    ];
    for (actual, expected) in sample.leads_mv.into_iter().zip(expected) {
        close(actual, expected);
    }
    let shifted =
        EcgSample::from_electrodes(Duration::ZERO, potentials.map(|value| value + 7.25)).unwrap();
    for lead in Lead::ALL {
        close(
            sample.leads_mv[lead as usize],
            shifted.leads_mv[lead as usize],
        );
    }
    close(
        sample.leads_mv[Lead::II as usize],
        sample.leads_mv[Lead::I as usize] + sample.leads_mv[Lead::III as usize],
    );
    close(
        sample.leads_mv[Lead::Avr as usize]
            + sample.leads_mv[Lead::Avl as usize]
            + sample.leads_mv[Lead::Avf as usize],
        0.0,
    );
}

#[test]
fn forward_dipole_solution_has_correct_units_polarity_distance_and_conductivity() {
    let mut torso = TorsoModel {
        electrodes_m: [[1.0, 0.0, 0.0]; 10],
        ..TorsoModel::default()
    };
    torso.electrodes_m[Electrode::La as usize] = [-1.0, 0.0, 0.0];
    torso.electrodes_m[Electrode::Ll as usize] = [0.0, 1.0, 0.0];
    torso.electrodes_m[Electrode::Rl as usize] = [2.0, 0.0, 0.0];
    let source = CurrentDipole {
        position_m: [0.0; 3],
        moment_a_m: [0.001, 0.0, 0.0],
    };
    let sample = torso.capture(Duration::ZERO, &[source]).unwrap();
    let expected_mv = 1_000.0 * 0.001 / (4.0 * PI * 0.2);
    close(sample.electrodes_mv[Electrode::Ra as usize], expected_mv);
    close(sample.electrodes_mv[Electrode::La as usize], -expected_mv);
    close(sample.electrodes_mv[Electrode::Ll as usize], 0.0);
    close(
        sample.electrodes_mv[Electrode::Rl as usize],
        expected_mv / 4.0,
    );
    torso.conductivity_s_m *= 2.0;
    let attenuated = torso.capture(Duration::ZERO, &[source]).unwrap();
    close(attenuated.electrodes_mv[0], expected_mv / 2.0);
}

#[test]
fn limb_root_capture_avoids_distal_free_space_attenuation_without_normalizing_leads() {
    let mut model = EcgModel::new(EcgModelParameters::default()).unwrap();
    let mut distal = TorsoModel::default();
    distal.electrodes_m[..4].copy_from_slice(&[
        [-0.45, 0.35, 0.0],
        [0.45, 0.35, 0.0],
        [0.10, 1.05, 0.0],
        [-0.10, 1.05, 0.0],
    ]);
    let mut peaks = [0.0_f64; 12];
    let mut distal_ii_peak = 0.0_f64;
    for tick in 1..=2_400 {
        let sample = model.advance(tick % 800 == 1, tick % 800 == 151).unwrap();
        let old = distal.capture(sample.elapsed, model.sources()).unwrap();
        distal_ii_peak = distal_ii_peak.max(old.leads_mv[Lead::II as usize].abs());
        for (peak, voltage) in peaks.iter_mut().zip(sample.leads_mv) {
            *peak = peak.max(voltage.abs());
        }
        close(
            sample.leads_mv[Lead::II as usize],
            sample.leads_mv[Lead::I as usize] + sample.leads_mv[Lead::III as usize],
        );
        // A source-strength change must still scale every lead, not be normalized away.
        if tick == 180 {
            let weaker: Vec<_> = model
                .sources()
                .iter()
                .map(|source| CurrentDipole {
                    moment_a_m: source.moment_a_m.map(|value| value * 0.5),
                    ..*source
                })
                .collect();
            let reduced = model
                .parameters()
                .torso
                .capture(sample.elapsed, &weaker)
                .unwrap();
            assert!(sample.leads_mv.iter().any(|value| value.abs() > 0.01));
            for (actual, original) in reduced.leads_mv.into_iter().zip(sample.leads_mv) {
                close(actual, original * 0.5);
            }
        }
    }
    let ii_peak = peaks[Lead::II as usize];
    let chest_peak = peaks[6..].iter().copied().fold(0.0_f64, f64::max);
    eprintln!(
        "ECG peak mV: {peaks:?}; distal II: {distal_ii_peak:.4}; II/chest: {:.3}",
        ii_peak / chest_peak
    );
    assert!((0.15..2.0).contains(&ii_peak), "{peaks:?}");
    assert!((0.15..2.0).contains(&(ii_peak / chest_peak)), "{peaks:?}");
    assert!(ii_peak > 5.0 * distal_ii_peak);
    assert!((peaks[Lead::I as usize] - ii_peak).abs() > 0.01);
}

#[test]
fn distributed_sources_superpose_and_are_invariant_to_coordinate_translation() {
    let torso = TorsoModel::default();
    let a = CurrentDipole {
        position_m: [0.0; 3],
        moment_a_m: [0.001, 0.0, 0.0],
    };
    let b = CurrentDipole {
        position_m: [0.02, 0.01, 0.0],
        moment_a_m: [0.0, 0.002, 0.001],
    };
    let first = torso.capture(Duration::ZERO, &[a]).unwrap();
    let second = torso.capture(Duration::ZERO, &[b]).unwrap();
    let combined = torso.capture(Duration::ZERO, &[a, b]).unwrap();
    for lead in Lead::ALL {
        let index = lead as usize;
        close(
            combined.leads_mv[index],
            first.leads_mv[index] + second.leads_mv[index],
        );
    }
    let translate = |point: [f64; 3]| [point[0] + 1.0, point[1] - 2.0, point[2] + 0.5];
    let moved = TorsoModel {
        electrodes_m: torso.electrodes_m.map(translate),
        ..torso
    }
    .capture(
        Duration::ZERO,
        &[a, b].map(|source| CurrentDipole {
            position_m: translate(source.position_m),
            ..source
        }),
    )
    .unwrap();
    for (actual, expected) in moved.leads_mv.into_iter().zip(combined.leads_mv) {
        close(actual, expected);
    }
}

#[test]
fn electrode_misplacement_and_cable_reversal_change_only_the_expected_leads() {
    let torso = TorsoModel::default();
    let source = CurrentDipole {
        position_m: [0.0; 3],
        moment_a_m: [0.001, 0.002, 0.001],
    };
    let reference = torso.capture(Duration::ZERO, &[source]).unwrap();
    let mut misplaced = torso;
    misplaced.electrodes_m[Electrode::V2 as usize][1] -= 0.04;
    let altered = misplaced.capture(Duration::ZERO, &[source]).unwrap();
    for lead in Lead::ALL {
        if lead != Lead::V2 {
            close(
                altered.leads_mv[lead as usize],
                reference.leads_mv[lead as usize],
            );
        }
    }
    assert!(
        (altered.leads_mv[Lead::V2 as usize] - reference.leads_mv[Lead::V2 as usize]).abs() > 0.001
    );
    let mut reversed = torso;
    reversed
        .electrodes_m
        .swap(Electrode::Ra as usize, Electrode::La as usize);
    let reversed = reversed.capture(Duration::ZERO, &[source]).unwrap();
    close(
        reversed.leads_mv[Lead::I as usize],
        -reference.leads_mv[Lead::I as usize],
    );
    close(
        reversed.leads_mv[Lead::II as usize],
        reference.leads_mv[Lead::III as usize],
    );
    close(
        reversed.leads_mv[Lead::Avr as usize],
        reference.leads_mv[Lead::Avl as usize],
    );
    for lead in [Lead::V1, Lead::V2, Lead::V3, Lead::V4, Lead::V5, Lead::V6] {
        close(
            reversed.leads_mv[lead as usize],
            reference.leads_mv[lead as usize],
        );
    }
    let mut moved_rl = torso;
    moved_rl.electrodes_m[Electrode::Rl as usize] = [-0.20, 0.5, 0.05];
    let moved_rl = moved_rl.capture(Duration::ZERO, &[source]).unwrap();
    assert_ne!(
        moved_rl.electrodes_mv[Electrode::Rl as usize],
        reference.electrodes_mv[Electrode::Rl as usize]
    );
    assert_eq!(moved_rl.leads_mv, reference.leads_mv);
}

#[test]
fn membrane_gradients_generate_depolarization_and_repolarization_not_plateau_voltage() {
    let mut model = EcgModel::new(strand_parameters()).unwrap();
    for tick in 1..=400 {
        let sample = model.advance(false, tick == 1).unwrap();
        if tick <= 11 || tick == 100 || tick == 400 {
            assert!(
                sample.leads_mv.iter().all(|value| *value == 0.0),
                "{tick}: {sample:?}"
            );
        }
        if tick == 25 || tick == 220 {
            assert!(
                sample.leads_mv[Lead::I as usize] > 0.0,
                "{tick}: {sample:?}"
            );
            assert!(
                model
                    .sources()
                    .iter()
                    .map(|source| source.moment_a_m[0])
                    .sum::<f64>()
                    > 0.0
            );
        }
    }
    for site in 0..STRAND_SITES {
        assert_eq!(
            model.last_activations()[0][site],
            Some(Duration::from_secs_f64(
                (11.0 + 40.0 * site as f64 / (STRAND_SITES - 1) as f64) / 1_000.0
            ))
        );
    }
}

#[test]
fn conduction_speed_controls_spatial_arrival_and_refractory_stimuli_do_not_reset_the_ap() {
    let mut fast = EcgModel::new(strand_parameters()).unwrap();
    let mut slow_parameters = strand_parameters();
    slow_parameters.strands[0].conduction_velocity_m_s = 0.5;
    let mut slow = EcgModel::new(slow_parameters).unwrap();
    for tick in 1..=100 {
        fast.advance(false, tick == 1).unwrap();
        slow.advance(false, tick == 1).unwrap();
    }
    assert_eq!(
        fast.last_activations()[0][STRAND_SITES - 1],
        Some(Duration::from_millis(51))
    );
    assert_eq!(
        slow.last_activations()[0][STRAND_SITES - 1],
        Some(Duration::from_millis(91))
    );
    let mut no_stimulus = fast.clone();
    for tick in 101..=400 {
        let actual = fast.advance(false, tick == 201).unwrap();
        let expected = no_stimulus.advance(false, false).unwrap();
        assert_eq!(actual, expected);
    }
    fast.advance(false, true).unwrap();
    for _ in 0..60 {
        fast.advance(false, false).unwrap();
    }
    assert_eq!(
        fast.last_activations()[0][0],
        Some(Duration::from_millis(411))
    );
    assert_eq!(
        fast.last_activations()[0][STRAND_SITES - 1],
        Some(Duration::from_millis(451))
    );
}

#[test]
fn geometry_and_source_errors_are_explicit_and_updates_are_atomic() {
    let source = CurrentDipole {
        position_m: [0.0; 3],
        moment_a_m: [0.001, 0.0, 0.0],
    };
    let mut torso = TorsoModel::default();
    torso.electrodes_m[0] = source.position_m;
    assert!(torso.capture(Duration::ZERO, &[source]).is_err());
    assert!(EcgSample::from_electrodes(Duration::ZERO, [f64::NAN; 10]).is_err());
    for value in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let mut parameters = strand_parameters();
        parameters.strands[0].conduction_velocity_m_s = value;
        assert!(EcgModel::new(parameters).is_err());
        let torso = TorsoModel {
            conductivity_s_m: value,
            ..TorsoModel::default()
        };
        assert!(torso.capture(Duration::ZERO, &[source]).is_err());
    }
    let mut parameters = strand_parameters();
    parameters.strands[0].end_m = parameters.strands[0].start_m;
    assert!(EcgModel::new(parameters).is_err());
    let mut parameters = strand_parameters();
    parameters.strands[0].distal_apd_ms = 80.0;
    assert!(EcgModel::new(parameters).is_err());
    let mut parameters = strand_parameters();
    parameters.strands[0].activation_delay_ms = 1_001.0;
    assert!(EcgModel::new(parameters).is_err());

    let mut model = EcgModel::new(strand_parameters()).unwrap();
    for tick in 1..=25 {
        model.advance(false, tick == 1).unwrap();
    }
    let before = model.clone();
    let mut invalid = TorsoModel::default();
    invalid.electrodes_m[0][0] = f64::NAN;
    assert!(model.set_torso(invalid).is_err());
    assert_eq!(model, before);
    let mut moved = TorsoModel::default();
    moved.electrodes_m[Electrode::V1 as usize][0] -= 0.05;
    model.set_torso(moved).unwrap();
    assert_ne!(model.output(), before.output());
    assert_eq!(model.last_activations(), before.last_activations());
    for _ in 0..20 {
        let sample = model.advance(false, false).unwrap();
        assert_eq!(
            sample,
            moved.capture(sample.elapsed, model.sources()).unwrap()
        );
    }

    let mut parameters = strand_parameters();
    parameters.strands[0].cross_section_m2 = 1e307;
    let mut model = EcgModel::new(parameters).unwrap();
    for tick in 1..=11 {
        model.advance(false, tick == 1).unwrap();
    }
    let mut failed = false;
    for _ in 0..40 {
        let before = model.clone();
        if model.advance(false, false).is_err() {
            assert_eq!(model, before);
            failed = true;
            break;
        }
    }
    assert!(
        failed,
        "extreme source strength must overflow during activation"
    );
}

#[test]
fn sensor_artifacts_add_bounded_noise_without_changing_physiology_or_random_streams() {
    use vitalsim::physiology::cardiac::{EcgArtifactParameters, EcgModel};

    // Same pacing timeline with and without artifacts: identical activation
    // bookkeeping and identical raw sources; only published voltages differ.
    let mut raw = EcgModel::new(EcgModelParameters::default()).unwrap();
    let mut corrupted = EcgModel::new(EcgModelParameters::default()).unwrap();
    corrupted
        .set_artifacts(RandomSeed(42), EcgArtifactParameters::moderate())
        .unwrap();
    assert!(corrupted.artifacts_enabled());
    assert!(!raw.artifacts_enabled());

    let mut raw_energy = 0.0;
    let mut corrupted_energy = 0.0;
    let mut baseline_offsets = Vec::new();
    for tick in 1..=2_000 {
        let atrial = tick == 1;
        let ventricular = tick == 151;
        let plain = raw.advance(atrial, ventricular).unwrap();
        let noisy = corrupted.advance(atrial, ventricular).unwrap();
        assert_eq!(plain.elapsed, noisy.elapsed);
        // Lead equations still hold algebraically on corrupted voltages only if
        // artifacts were per-lead independent; instead verify boundedness.
        for (value, reference) in noisy.leads_mv.iter().zip(plain.leads_mv) {
            let offset = value - reference;
            assert!(offset.abs() < 2.0, "artifact offset out of bounds: {offset}");
            baseline_offsets.push(offset);
        }
        raw_energy += plain.leads_mv.iter().map(|value| value * value).sum::<f64>();
        corrupted_energy += noisy.leads_mv.iter().map(|value| value * value).sum::<f64>();
    }
    assert!(raw_energy > 0.0);
    assert!(corrupted_energy > raw_energy, "artifacts must add energy");
    // Moderate broadband noise dominates: RMS offset near the configured 0.25 mV.
    let mean = baseline_offsets.iter().sum::<f64>() / baseline_offsets.len() as f64;
    let rms = (baseline_offsets.iter().map(|value| value * value).sum::<f64>()
        / baseline_offsets.len() as f64
        - mean * mean)
        .sqrt();
    assert!((0.15..=0.5).contains(&rms), "artifact RMS {rms} mV");

    // Disabling stops artifact offsets: subsequent samples must equal the raw
    // projection of the same tissue state.
    corrupted.disable_artifacts();
    assert!(!corrupted.artifacts_enabled());
    let mut plain_tail = raw.clone();
    for _ in 0..500 {
        let expected = plain_tail.advance(false, false).unwrap();
        let actual = corrupted.advance(false, false).unwrap();
        assert_eq!(actual.leads_mv, expected.leads_mv);
        assert_eq!(actual.elapsed, expected.elapsed);
    }
}

#[test]
fn artifact_severity_ordering_matches_measured_real_record_bands() {
    use vitalsim::physiology::cardiac::{EcgArtifactModel, EcgArtifactParameters};
    use vitalsim::physiology::stochastic::{RandomSeed, RandomStream};

    // Measured real bands (references/REAL_REFERENCE_TARGETS.md): cleanest MIT-BIH
    // ~0.12 mV, typical ~0.17-0.44 mV, Noise Stress Test 0 dB ~0.6 mV.
    let levels = [
        (EcgArtifactParameters::clean(), 0.05),
        (EcgArtifactParameters::mild(), 0.2),
        (EcgArtifactParameters::moderate(), 0.45),
        (EcgArtifactParameters::heavy(), 1.2),
    ];
    let mut previous = 0.0;
    for (parameters, ceiling) in levels {
        let mut model = EcgArtifactModel::new(parameters).unwrap();
        let mut random = RandomSeed(7).stream(RandomStream::SensorArtifacts);
        let mut squares = 0.0;
        let samples = 40_000;
        for _ in 0..samples {
            model.advance(&mut random).unwrap();
            let value = model.sample_mv(&mut random).unwrap();
            squares += value * value;
        }
        let rms = (squares / samples as f64).sqrt();
        assert!(rms > previous, "severity ladder must increase: {previous} -> {rms}");
        assert!(rms < ceiling, "{parameters:?} produced {rms} mV RMS");
        previous = rms;
    }
}
