use std::{collections::BTreeSet, time::Duration};

use vitalsim::physiology::cardiac::{
    AtrialSource, CardiacControls, CardiacModel, CardiacModelOutput, EcgModel, EcgModelParameters,
    Rhythm, VentricularSource, ecg::Lead, waveform::STRAND_SITES,
};

fn neutral() -> CardiacControls {
    CardiacControls {
        sympathetic: 0.5,
        parasympathetic: 0.5,
    }
}

fn events(rhythm: Rhythm, milliseconds: usize) -> Vec<CardiacModelOutput> {
    let mut model = CardiacModel::new(rhythm.parameters()).unwrap();
    (0..milliseconds)
        .filter_map(|_| {
            let output = model.advance(neutral()).unwrap();
            (output.atrial_activation || output.ventricular_activation).then_some(output)
        })
        .collect()
}

fn ventricular(events: &[CardiacModelOutput]) -> Vec<CardiacModelOutput> {
    events
        .iter()
        .copied()
        .filter(|event| event.ventricular_activation)
        .collect()
}

fn intervals(events: &[CardiacModelOutput]) -> Vec<u128> {
    events
        .windows(2)
        .map(|pair| (pair[1].elapsed - pair[0].elapsed).as_millis())
        .collect()
}

fn coupled(rhythm: Rhythm, milliseconds: usize) -> (CardiacModel, EcgModel, f64) {
    let mut cardiac = CardiacModel::new(rhythm.parameters()).unwrap();
    let mut ecg = EcgModel::new(EcgModelParameters::default()).unwrap();
    let mut energy = 0.0;
    for _ in 0..milliseconds {
        let pacing = cardiac.advance(neutral()).unwrap();
        let sample = ecg.advance_cardiac(pacing).unwrap();
        assert_eq!(sample.elapsed, pacing.elapsed);
        assert_eq!(pacing.atrial_activation, pacing.atrial_source.is_some());
        assert_eq!(
            pacing.ventricular_activation,
            pacing.ventricular_source.is_some()
        );
        assert!(!pacing.effective_ejection || pacing.ventricular_activation);
        assert!(sample.leads_mv.iter().all(|value| value.is_finite()));
        assert!(
            (sample.leads_mv[Lead::II as usize]
                - sample.leads_mv[Lead::I as usize]
                - sample.leads_mv[Lead::III as usize])
                .abs()
                < 1e-10
        );
        energy += sample
            .leads_mv
            .iter()
            .map(|value| value * value)
            .sum::<f64>();
    }
    (cardiac, ecg, energy)
}

#[test]
fn every_preset_round_trips_and_produces_a_valid_ecg() {
    let mut names = BTreeSet::new();
    for rhythm in Rhythm::ALL {
        assert!(names.insert(rhythm.name()));
        assert_eq!(rhythm.name().parse::<Rhythm>().unwrap(), rhythm);
        assert_eq!(rhythm.parameters().rhythm, rhythm);
        let (cardiac, _, energy) = coupled(rhythm, 3_600);
        assert_eq!(energy > 0.0, rhythm != Rhythm::Asystole, "{rhythm:?}");
        let has_qrs = !matches!(
            rhythm,
            Rhythm::Asystole
                | Rhythm::VentricularStandstill
                | Rhythm::VentricularFibrillation
                | Rhythm::FineVentricularFibrillation
        );
        assert_eq!(
            cardiac.output().ventricular_activations > 0,
            has_qrs,
            "{rhythm:?}"
        );
    }
    for (name, expected) in [
        ("AFib-RVR", Rhythm::AtrialFibrillationRapid),
        ("Wenckebach", Rhythm::MobitzI),
        ("Mobitz_II", Rhythm::MobitzII),
        ("PVCs", Rhythm::PrematureVentricularContractions),
        ("torsades", Rhythm::TorsadesDePointes),
        ("PEA", Rhythm::PulselessElectricalActivity),
        ("WPW", Rhythm::WolffParkinsonWhite),
    ] {
        assert_eq!(name.parse::<Rhythm>().unwrap(), expected);
    }
    assert!("unknown rhythm".parse::<Rhythm>().is_err());
    assert!("pvt".parse::<Rhythm>().is_err());
}

#[test]
fn af_has_reproducible_irregular_rr_intervals_without_organized_p_waves() {
    let mut means = Vec::new();
    for rhythm in [
        Rhythm::AtrialFibrillationSlow,
        Rhythm::AtrialFibrillation,
        Rhythm::AtrialFibrillationRapid,
    ] {
        let trace = events(rhythm, 30_000);
        assert!(trace.iter().all(|event| !event.atrial_activation));
        let rr = intervals(&ventricular(&trace));
        assert!(rr.iter().max().unwrap() - rr.iter().min().unwrap() > 200);
        assert!(rr.iter().copied().collect::<BTreeSet<_>>().len() > 8);
        assert_eq!(trace, events(rhythm, 30_000));
        means.push(rr.iter().sum::<u128>() as f64 / rr.len() as f64);
    }
    assert!(means[0] > means[1] && means[1] > means[2]);
}

#[test]
fn av_blocks_have_progressive_or_fixed_pr_and_requested_drop_ratios() {
    for (rhythm, expected_pr) in [
        (Rhythm::FirstDegreeAvBlock, vec![280]),
        (Rhythm::MobitzI, vec![150, 230, 270]),
        (Rhythm::MobitzII, vec![150]),
        (Rhythm::AvBlock2To1, vec![150]),
        (Rhythm::HighGradeAvBlock, vec![150]),
    ] {
        let trace = events(rhythm, 30_000);
        let mut last_atrial = Duration::ZERO;
        let mut measured_pr = Vec::new();
        for event in &trace {
            if event.atrial_activation {
                last_atrial = event.elapsed;
            }
            if event.ventricular_activation {
                measured_pr.push((event.elapsed - last_atrial).as_millis());
            }
        }
        for (index, pr) in measured_pr.iter().enumerate() {
            assert_eq!(*pr, expected_pr[index % expected_pr.len()], "{rhythm:?}");
        }
        let atrial = trace.last().unwrap().atrial_activations;
        let ventricular = trace.last().unwrap().ventricular_activations;
        let expected = match rhythm {
            Rhythm::MobitzI => atrial - atrial / 4,
            Rhythm::MobitzII => atrial - atrial / 3,
            Rhythm::AvBlock2To1 => atrial / 2,
            Rhythm::HighGradeAvBlock => atrial / 4,
            _ => atrial,
        };
        assert_eq!(ventricular, expected, "{rhythm:?}");
    }
}

#[test]
fn flutter_ratios_and_reentrant_retrograde_intervals_are_not_rate_only_labels() {
    for (rhythm, rate) in [
        (Rhythm::AtrialFlutter, 150.0),
        (Rhythm::AtrialFlutter3To1, 100.0),
        (Rhythm::AtrialFlutter4To1, 75.0),
    ] {
        let beats = ventricular(&events(rhythm, 30_000));
        assert!((beats.last().unwrap().last_ventricular_rate_bpm.unwrap() - rate).abs() < 1e-6);
    }
    let variable = intervals(&ventricular(&events(
        Rhythm::AtrialFlutterVariableBlock,
        30_000,
    )));
    assert!(variable.iter().copied().collect::<BTreeSet<_>>().len() >= 3);
    for (rhythm, rp_ms) in [
        (Rhythm::AvNodalReentrantTachycardia, 20),
        (Rhythm::AvReentrantTachycardia, 100),
    ] {
        let mut last_v = Duration::ZERO;
        let mut count = 0;
        for event in events(rhythm, 10_000) {
            if event.ventricular_activation {
                last_v = event.elapsed;
            }
            if event.atrial_activation {
                assert_eq!(event.atrial_source, Some(AtrialSource::Retrograde));
                assert!(((event.elapsed - last_v).as_millis() as i128 - rp_ms).abs() <= 1);
                count += 1;
            }
        }
        assert!(count > 10);
    }
}

#[test]
fn ectopic_beats_have_origins_burst_lengths_and_compensatory_pauses() {
    use VentricularSource::{ConductedAtrial as C, PrematureVentricular as P};
    for (rhythm, pattern) in [
        (Rhythm::VentricularBigeminy, vec![C, P]),
        (Rhythm::VentricularTrigeminy, vec![C, C, P]),
    ] {
        let beats = ventricular(&events(rhythm, 20_000));
        for (index, beat) in beats.iter().enumerate() {
            assert_eq!(
                beat.ventricular_source,
                Some(pattern[index % pattern.len()])
            );
        }
        if rhythm == Rhythm::VentricularBigeminy {
            let rr = intervals(&beats);
            assert!((rr[0] as i64 - 350).abs() <= 1);
            assert!((rr[1] as i64 - 1_250).abs() <= 1);
        }
    }
    for (rhythm, expected_burst, source) in [
        (Rhythm::VentricularCouplets, 2, P),
        (Rhythm::VentricularTriplets, 3, P),
        (
            Rhythm::NonsustainedVentricularTachycardia,
            5,
            VentricularSource::VentricularTachycardia,
        ),
        (
            Rhythm::PrematureJunctionalContractions,
            1,
            VentricularSource::PrematureJunctional,
        ),
    ] {
        let mut longest = 0;
        let mut current = 0;
        for beat in ventricular(&events(rhythm, 20_000)) {
            if beat.ventricular_source == Some(source) {
                current += 1;
            } else {
                current = 0;
            }
            longest = longest.max(current);
        }
        assert_eq!(longest, expected_burst, "{rhythm:?}");
    }
    for rhythm in [
        Rhythm::PrematureAtrialContractions,
        Rhythm::BlockedPrematureAtrialContractions,
    ] {
        let trace = events(rhythm, 20_000);
        assert!(
            trace
                .iter()
                .any(|event| event.atrial_source == Some(AtrialSource::Ectopic(1)))
        );
        let atrial = trace.last().unwrap().atrial_activations;
        let ventricular = trace.last().unwrap().ventricular_activations;
        if rhythm == Rhythm::BlockedPrematureAtrialContractions {
            assert!(ventricular < atrial - 2);
        } else {
            assert!(ventricular.abs_diff(atrial) <= 1);
        }
    }
}

#[test]
fn sinus_variability_pauses_and_multifocal_origins_are_explicit() {
    for (rhythm, expected_long_interval) in [
        (Rhythm::SinusPause, 2_000),
        (Rhythm::SinoatrialExitBlock, 1_600),
    ] {
        let atrial: Vec<_> = events(rhythm, 20_000)
            .into_iter()
            .filter(|event| event.atrial_activation)
            .collect();
        assert!(
            intervals(&atrial)
                .iter()
                .any(|interval| (*interval as i64 - expected_long_interval).abs() <= 1)
        );
    }
    let atrial: Vec<_> = events(Rhythm::SinusArrhythmia, 20_000)
        .into_iter()
        .filter(|event| event.atrial_activation)
        .collect();
    let rr = intervals(&atrial);
    assert!(rr.iter().max().unwrap() - rr.iter().min().unwrap() > 200);
    for rhythm in [
        Rhythm::WanderingAtrialPacemaker,
        Rhythm::MultifocalAtrialTachycardia,
    ] {
        let mut origins = BTreeSet::new();
        for event in events(rhythm, 20_000) {
            if let Some(AtrialSource::Ectopic(focus)) = event.atrial_source {
                origins.insert(focus);
            }
        }
        assert_eq!(origins.len(), 3);
    }
}

#[test]
fn rhythm_changes_cancel_scheduled_ectopy_and_competing_events_are_consumed() {
    let mut model = CardiacModel::new(Rhythm::VentricularBigeminy.parameters()).unwrap();
    while !model.advance(neutral()).unwrap().ventricular_activation {}
    let before = model.output();
    model.set_parameters(Rhythm::Asystole.parameters()).unwrap();
    for _ in 0..2_000 {
        let output = model.advance(neutral()).unwrap();
        assert!(!output.atrial_activation && !output.ventricular_activation);
    }
    assert_eq!(
        model.output().ventricular_activations,
        before.ventricular_activations
    );
    assert_eq!(
        model.output().elapsed,
        before.elapsed + Duration::from_secs(2)
    );
    for rhythm in [
        Rhythm::VentricularBigeminy,
        Rhythm::NonsustainedVentricularTachycardia,
    ] {
        let mut parameters = rhythm.parameters();
        parameters.sa_rate_bpm = 60_000.0 / 175.0;
        parameters.av_refractory_ms = 0.0;
        let mut model = CardiacModel::new(parameters).unwrap();
        for _ in 0..20_000 {
            model.advance(neutral()).unwrap();
        }
        assert!(model.output().ventricular_activations > 10);
    }
    let mut parameters = Rhythm::AvNodalReentrantTachycardia.parameters();
    parameters.av_escape_rate_bpm = 200.0;
    parameters.sa_rate_bpm = 187.5;
    let mut model = CardiacModel::new(parameters).unwrap();
    for _ in 0..2_000 {
        let count = model.output().atrial_activations;
        let output = model.advance(neutral()).unwrap();
        assert_eq!(
            output.atrial_activations - count,
            u64::from(output.atrial_activation)
        );
    }
}

#[test]
fn paced_events_add_stimuli_and_context_changes_preserve_existing_action_potentials() {
    for (rhythm, atrial_paced, ventricular_paced) in [
        (Rhythm::AtrialPaced, true, false),
        (Rhythm::VentricularPaced, false, true),
        (Rhythm::DualChamberPaced, true, true),
    ] {
        let mut cardiac = CardiacModel::new(rhythm.parameters()).unwrap();
        let mut ecg = EcgModel::new(EcgModelParameters::default()).unwrap();
        let mut saw_atrial = false;
        let mut saw_ventricular = false;
        for _ in 0..1_500 {
            let output = cardiac.advance(neutral()).unwrap();
            let sample = ecg.advance_cardiac(output).unwrap();
            if output.atrial_source == Some(AtrialSource::Paced) {
                saw_atrial = true;
                assert!(sample.leads_mv.iter().any(|value| value.abs() > 0.001));
            }
            if output.ventricular_source == Some(VentricularSource::Paced) {
                saw_ventricular = true;
                assert!(sample.leads_mv.iter().any(|value| value.abs() > 0.001));
            }
        }
        assert_eq!(
            (saw_atrial, saw_ventricular),
            (atrial_paced, ventricular_paced)
        );
    }

    let (mut cardiac, mut ecg, _) = coupled(Rhythm::NormalSinus, 825);
    let mut recovery = ecg.clone();
    cardiac
        .set_parameters(Rhythm::Asystole.parameters())
        .unwrap();
    for _ in 0..250 {
        assert_eq!(
            ecg.advance_cardiac(cardiac.advance(neutral()).unwrap())
                .unwrap(),
            recovery.advance(false, false).unwrap()
        );
    }
    let before = ecg.clone();
    let mut invalid = cardiac.advance(neutral()).unwrap();
    invalid.ventricular_activation = true;
    assert!(ecg.advance_cardiac(invalid).is_err());
    assert_eq!(ecg, before);
}

#[test]
fn fibrillatory_regions_have_no_coherent_qrs_and_fine_vf_has_lower_voltage() {
    let mut coarse_pacing =
        CardiacModel::new(Rhythm::VentricularFibrillation.parameters()).unwrap();
    let mut fine_pacing =
        CardiacModel::new(Rhythm::FineVentricularFibrillation.parameters()).unwrap();
    let mut coarse = EcgModel::new(EcgModelParameters::default()).unwrap();
    let mut fine = coarse.clone();
    let mut energy = 0.0;
    for _ in 0..2_000 {
        let c = coarse
            .advance_cardiac(coarse_pacing.advance(neutral()).unwrap())
            .unwrap();
        let f = fine
            .advance_cardiac(fine_pacing.advance(neutral()).unwrap())
            .unwrap();
        for (coarse, fine) in c.leads_mv.into_iter().zip(f.leads_mv) {
            assert!((fine - coarse * 0.1).abs() < 1e-10);
            energy += coarse * coarse;
        }
    }
    assert!(energy > 0.01);
    assert_eq!(coarse_pacing.output().ventricular_activations, 0);
    assert_eq!(coarse_pacing.output().last_ventricular_rate_bpm, None);
    assert!(
        coarse.last_activations()[2..]
            .iter()
            .all(|strand| strand.iter().any(Option::is_some))
    );
    let (_, af, _) = coupled(Rhythm::AtrialFibrillation, 2_000);
    assert!(
        af.last_activations()[..2]
            .iter()
            .all(|strand| strand.iter().any(Option::is_some))
    );
}

#[test]
fn conduction_and_polymorphic_presets_change_spatial_recruitment() {
    let (_, normal, _) = coupled(Rhythm::NormalSinus, 3_000);
    let (_, rbbb, _) = coupled(Rhythm::RightBundleBranchBlock, 3_000);
    let (_, lbbb, _) = coupled(Rhythm::LeftBundleBranchBlock, 3_000);
    assert!(
        rbbb.last_activations()[5][STRAND_SITES - 1].unwrap()
            - normal.last_activations()[5][STRAND_SITES - 1].unwrap()
            > Duration::from_millis(60)
    );
    assert!(
        lbbb.last_activations()[4][STRAND_SITES - 1].unwrap()
            - normal.last_activations()[4][STRAND_SITES - 1].unwrap()
            > Duration::from_millis(50)
    );
    for rhythm in [
        Rhythm::VentricularTachycardia,
        Rhythm::PolymorphicVentricularTachycardia,
        Rhythm::TorsadesDePointes,
    ] {
        let mut cardiac = CardiacModel::new(rhythm.parameters()).unwrap();
        let mut ecg = EcgModel::new(EcgModelParameters::default()).unwrap();
        let mut last_v = Duration::ZERO;
        let mut sequences = BTreeSet::new();
        for _ in 0..4_000 {
            let output = cardiac.advance(neutral()).unwrap();
            if output.ventricular_activation {
                last_v = output.elapsed;
            }
            ecg.advance_cardiac(output).unwrap();
            if last_v != Duration::ZERO && output.elapsed - last_v == Duration::from_millis(200) {
                let signature = ecg.last_activations()[2..].iter().enumerate().fold(
                    0_u8,
                    |bits, (index, sites)| {
                        bits | (u8::from(sites[0] > sites[STRAND_SITES - 1]) << index)
                    },
                );
                sequences.insert(signature);
            }
        }
        if rhythm == Rhythm::VentricularTachycardia {
            assert_eq!(sequences.len(), 1);
        } else {
            assert!(sequences.len() > 1, "{rhythm:?}: {sequences:?}");
        }
    }
}
