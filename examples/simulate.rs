//! Finite, unvalidated headless simulation; stdout is raw 1,000 Hz CSV.
use std::io::{self, BufWriter, Write};

use uom::si::ratio::percent;
use vitalsim::physiology::{
    Patient, PatientControls, PatientParameters, RespiratoryControls,
    cardiac::{CardiacControls, EcgArtifactParameters, Rhythm, ecg::Lead},
    circulation::{HemodynamicParameters, HemodynamicState},
    respiratory::{GasModelParameters, GasModelState},
    stochastic::RandomSeed,
    variability::PatientVariabilityParameters,
};

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    vitalsim::logging::init()?;
    let mut args = std::env::args().skip(1);
    let seconds = args
        .next()
        .map(|value| value.parse::<u64>())
        .transpose()?
        .unwrap_or(10);
    let seed = args
        .next()
        .map(|value| value.parse::<u64>())
        .transpose()?
        .unwrap_or(42);
    let ticks = seconds.checked_mul(1_000).filter(|ticks| *ticks > 0);
    let ticks = ticks.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "duration must be positive whole seconds without millisecond overflow",
        )
    })?;

    // Illustrative reduced-order setup, not a calibrated reference patient.
    let parameters = PatientParameters {
        cardiac: Rhythm::NormalSinus.parameters(),
        circulation: HemodynamicParameters {
            arterial_compliance_l_mmhg: 0.0015,
            venous_compliance_l_mmhg: 0.2,
            arterial_unstressed_volume_l: 0.3,
            venous_unstressed_volume_l: 3.7,
            systemic_resistance_mmhg_min_l: 18.0,
            stroke_volume_l: 0.07,
        },
        circulation_initial: HemodynamicState {
            arterial_volume_l: 0.45,
            venous_volume_l: 4.55,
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
    };
    let controls = PatientControls {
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
    };
    let mut patient = Patient::new(parameters, controls)?;
    patient.set_breath_resolved_ventilation(true);
    patient.set_variability(
        RandomSeed(seed),
        PatientVariabilityParameters::pronounced_respiratory(),
    )?;
    // Optional sensor artifacts: --artifact clean|mild|moderate|heavy|off.
    if let Some(level) = args.next() {
        let parameters = match level.as_str() {
            "clean" => EcgArtifactParameters::clean(),
            "mild" => EcgArtifactParameters::mild(),
            "moderate" => EcgArtifactParameters::moderate(),
            "heavy" => EcgArtifactParameters::heavy(),
            "off" => {
                patient.disable_ecg_artifacts();
                EcgArtifactParameters::default()
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "artifact level must be clean, mild, moderate, heavy, or off",
                )
                .into());
            }
        };
        if level != "off" {
            patient.set_ecg_artifacts(RandomSeed(seed.wrapping_add(1)), parameters)?;
        }
    }
    if args.next().is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: cargo run --example simulate -- [seconds] [seed] [artifact]",
        )
        .into());
    }

    let mut csv = BufWriter::new(io::stdout().lock());
    write!(
        csv,
        "elapsed_ms,atrial_event,ventricular_event,ejected_volume_l,arterial_pressure_mmhg,venous_pressure_mmhg,systemic_flow_l_min,cardiac_output_l_min,last_ventricular_rate_bpm,alveolar_o2_mmhg,alveolar_co2_mmhg,arterial_saturation_percent,last_breath_rate_bpm,autonomic_balance,stroke_volume_factor,respiratory_rate_factor,tidal_volume_factor"
    )?;
    for lead in Lead::ALL {
        write!(csv, ",ecg_{lead:?}_mv")?;
    }
    writeln!(csv)?;
    for _ in 0..ticks {
        let output = patient.try_sample()?;
        let variation = patient.variability().expect("variability configured above");
        let circulation = output.circulation;
        let respiratory = output.respiratory;
        write!(
            csv,
            "{},{},{},{:.9},{:.6},{:.6},{:.6},{},{},{:.6},{:.6},{},{},{:.9},{:.9},{:.9},{:.9}",
            output.elapsed.as_millis(),
            u8::from(output.cardiac.atrial_activation),
            u8::from(output.cardiac.ventricular_activation),
            circulation.ejected_volume_l,
            circulation.arterial_pressure_mmhg,
            circulation.venous_pressure_mmhg,
            circulation.systemic_flow_l_min,
            optional(circulation.cardiac_output_l_min),
            optional(output.cardiac.last_ventricular_rate_bpm),
            respiratory.alveolar_o2_mmhg,
            respiratory.alveolar_co2_mmhg,
            optional(
                respiratory
                    .arterial_blood_gas
                    .map(|gas| gas.oxygen_saturation.get::<percent>())
            ),
            optional(respiratory.last_breath_rate_bpm),
            variation.autonomic_balance,
            variation.stroke_volume_factor,
            variation.respiratory_rate_factor,
            variation.tidal_volume_factor,
        )?;
        for voltage in output.ecg.leads_mv {
            write!(csv, ",{voltage:.9}")?;
        }
        writeln!(csv)?;
    }
    csv.flush()?;
    tracing::info!(
        elapsed_ms = patient.output().elapsed.as_millis(),
        "Simulation complete"
    );
    Ok(())
}

fn optional(value: Option<f64>) -> String {
    value.map_or_else(String::new, |value| format!("{value:.6}"))
}
