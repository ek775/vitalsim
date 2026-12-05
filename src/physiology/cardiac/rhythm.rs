//! Finite educational rhythm catalog, not an exhaustive clinical taxonomy.
use std::{fmt, str::FromStr};

use super::model::PacingParameters;

macro_rules! rhythms {
    ($($variant:ident => $name:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
        pub enum Rhythm { $(#[serde(rename = $name)] $variant),+ }

        impl Rhythm {
            pub const ALL: [Self; [$(stringify!($variant)),+].len()] = [$(Self::$variant),+];

            pub fn name(self) -> &'static str {
                match self { $(Self::$variant => $name),+ }
            }
        }
    };
}

rhythms! {
    NormalSinus => "Normal sinus rhythm",
    SinusBradycardia => "Sinus bradycardia",
    SinusTachycardia => "Sinus tachycardia",
    SinusArrhythmia => "Respiratory sinus arrhythmia",
    SinusPause => "Sinus pause",
    SinusArrest => "Sinus arrest with junctional escape",
    SinoatrialExitBlock => "Sinoatrial exit block",
    AtrialEscape => "Atrial escape rhythm",
    EctopicAtrialRhythm => "Ectopic atrial rhythm",
    WanderingAtrialPacemaker => "Wandering atrial pacemaker",
    AtrialTachycardia => "Focal atrial tachycardia",
    MultifocalAtrialTachycardia => "Multifocal atrial tachycardia",
    AtrialFlutter => "Atrial flutter 2:1",
    AtrialFlutter3To1 => "Atrial flutter 3:1",
    AtrialFlutter4To1 => "Atrial flutter 4:1",
    AtrialFlutterVariableBlock => "Atrial flutter with variable block",
    AtrialFibrillation => "Atrial fibrillation",
    AtrialFibrillationRapid => "Atrial fibrillation with rapid ventricular response",
    AtrialFibrillationSlow => "Atrial fibrillation with slow ventricular response",
    SupraventricularTachycardia => "Supraventricular tachycardia",
    AvNodalReentrantTachycardia => "AV nodal reentrant tachycardia",
    AvReentrantTachycardia => "Orthodromic AV reentrant tachycardia",
    JunctionalEscape => "Junctional escape rhythm",
    AcceleratedJunctional => "Accelerated junctional rhythm",
    JunctionalTachycardia => "Junctional tachycardia",
    PrematureAtrialContractions => "Premature atrial contractions",
    BlockedPrematureAtrialContractions => "Blocked premature atrial contractions",
    PrematureJunctionalContractions => "Premature junctional contractions",
    PrematureVentricularContractions => "Premature ventricular contractions",
    VentricularBigeminy => "Ventricular bigeminy",
    VentricularTrigeminy => "Ventricular trigeminy",
    VentricularCouplets => "Ventricular couplets",
    VentricularTriplets => "Ventricular triplets",
    NonsustainedVentricularTachycardia => "Nonsustained ventricular tachycardia",
    FirstDegreeAvBlock => "First degree AV block",
    MobitzI => "Second degree AV block Mobitz I",
    MobitzII => "Second degree AV block Mobitz II",
    AvBlock2To1 => "Second degree AV block 2:1",
    HighGradeAvBlock => "High grade AV block",
    CompleteAvBlock => "Complete AV block with junctional escape",
    CompleteAvBlockVentricularEscape => "Complete AV block with ventricular escape",
    Idioventricular => "Idioventricular rhythm",
    AcceleratedIdioventricular => "Accelerated idioventricular rhythm",
    VentricularTachycardia => "Monomorphic ventricular tachycardia",
    PulselessVentricularTachycardia => "Pulseless ventricular tachycardia",
    PolymorphicVentricularTachycardia => "Polymorphic ventricular tachycardia",
    TorsadesDePointes => "Torsades de pointes",
    VentricularFlutter => "Ventricular flutter",
    VentricularFibrillation => "Ventricular fibrillation",
    FineVentricularFibrillation => "Fine ventricular fibrillation",
    Asystole => "Asystole",
    VentricularStandstill => "Ventricular standstill",
    PulselessElectricalActivity => "Pulseless electrical activity",
    RightBundleBranchBlock => "Right bundle branch block",
    LeftBundleBranchBlock => "Left bundle branch block",
    LeftAnteriorFascicularBlock => "Left anterior fascicular block",
    LeftPosteriorFascicularBlock => "Left posterior fascicular block",
    WolffParkinsonWhite => "Wolff Parkinson White pattern",
    AtrialPaced => "Atrial paced rhythm",
    VentricularPaced => "Ventricular paced rhythm",
    DualChamberPaced => "Dual chamber paced rhythm",
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RhythmParseError;

impl fmt::Display for RhythmParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unsupported cardiac rhythm")
    }
}

impl std::error::Error for RhythmParseError {}

fn normalize(name: &str) -> String {
    name.split(|c: char| c.is_ascii_whitespace() || c == '-' || c == '_')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

impl FromStr for Rhythm {
    type Err = RhythmParseError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let name = normalize(name);
        let alias = match name.as_str() {
            "nsr" | "normal sinus" => Some(Self::NormalSinus),
            "sinus arrhythmia" => Some(Self::SinusArrhythmia),
            "sinus arrest" => Some(Self::SinusArrest),
            "atrial tachycardia" => Some(Self::AtrialTachycardia),
            "wap" => Some(Self::WanderingAtrialPacemaker),
            "mat" => Some(Self::MultifocalAtrialTachycardia),
            "atrial flutter" | "afl" | "atrial flutter 2 to 1" => Some(Self::AtrialFlutter),
            "atrial flutter 3 to 1" => Some(Self::AtrialFlutter3To1),
            "atrial flutter 4 to 1" => Some(Self::AtrialFlutter4To1),
            "af" | "afib" => Some(Self::AtrialFibrillation),
            "af rvr" | "afib rvr" => Some(Self::AtrialFibrillationRapid),
            "af svr" | "afib svr" => Some(Self::AtrialFibrillationSlow),
            "svt" => Some(Self::SupraventricularTachycardia),
            "avnrt" => Some(Self::AvNodalReentrantTachycardia),
            "avrt" => Some(Self::AvReentrantTachycardia),
            "junctional escape" => Some(Self::JunctionalEscape),
            "accelerated junctional" => Some(Self::AcceleratedJunctional),
            "pac" | "pacs" => Some(Self::PrematureAtrialContractions),
            "pjc" | "pjcs" => Some(Self::PrematureJunctionalContractions),
            "pvc" | "pvcs" => Some(Self::PrematureVentricularContractions),
            "bigeminy" => Some(Self::VentricularBigeminy),
            "trigeminy" => Some(Self::VentricularTrigeminy),
            "nsvt" => Some(Self::NonsustainedVentricularTachycardia),
            "first degree heart block" => Some(Self::FirstDegreeAvBlock),
            "wenckebach" | "mobitz i" | "mobitz 1" => Some(Self::MobitzI),
            "mobitz ii" | "mobitz 2" => Some(Self::MobitzII),
            "2:1 av block" | "2 to 1 av block" => Some(Self::AvBlock2To1),
            "complete av block" | "third degree av block" | "complete heart block" => {
                Some(Self::CompleteAvBlock)
            }
            "aivr" => Some(Self::AcceleratedIdioventricular),
            "vt" | "vtach" | "ventricular tachycardia" => Some(Self::VentricularTachycardia),
            "pulseless vt" => Some(Self::PulselessVentricularTachycardia),
            "polymorphic vt" => Some(Self::PolymorphicVentricularTachycardia),
            "torsades" | "tdp" => Some(Self::TorsadesDePointes),
            "vf" | "vfib" | "coarse ventricular fibrillation" => {
                Some(Self::VentricularFibrillation)
            }
            "fine vf" => Some(Self::FineVentricularFibrillation),
            "pea" => Some(Self::PulselessElectricalActivity),
            "rbbb" => Some(Self::RightBundleBranchBlock),
            "lbbb" => Some(Self::LeftBundleBranchBlock),
            "lafb" => Some(Self::LeftAnteriorFascicularBlock),
            "lpfb" => Some(Self::LeftPosteriorFascicularBlock),
            "wpw" => Some(Self::WolffParkinsonWhite),
            _ => None,
        };
        alias
            .or_else(|| {
                Self::ALL
                    .into_iter()
                    .find(|rhythm| normalize(rhythm.name()) == name)
            })
            .ok_or(RhythmParseError)
    }
}

impl Rhythm {
    /// Editable illustrative defaults; `rhythm` also selects event dynamics.
    pub fn parameters(self) -> PacingParameters {
        let mut p = PacingParameters {
            rhythm: self,
            sa_rate_bpm: 75.0,
            av_escape_rate_bpm: 45.0,
            av_conduction_enabled: true,
            av_delay_ms: 150.0,
            av_refractory_ms: 300.0,
            sympathetic_gain: 0.0,
            parasympathetic_gain: 0.0,
        };
        match self {
            Self::NormalSinus
            | Self::SinusBradycardia
            | Self::SinusTachycardia
            | Self::SinusArrhythmia
            | Self::SinusPause
            | Self::SinoatrialExitBlock => {
                p.sympathetic_gain = 0.5;
                p.parasympathetic_gain = 0.5;
                if self == Self::SinusBradycardia {
                    p.sa_rate_bpm = 45.0;
                }
                if self == Self::SinusTachycardia {
                    p.sa_rate_bpm = 130.0;
                }
            }
            Self::AtrialEscape => p.sa_rate_bpm = 50.0,
            Self::EctopicAtrialRhythm => p.sa_rate_bpm = 80.0,
            Self::WanderingAtrialPacemaker => p.sa_rate_bpm = 70.0,
            Self::AtrialTachycardia => p.sa_rate_bpm = 150.0,
            Self::MultifocalAtrialTachycardia => {
                p.sa_rate_bpm = 130.0;
                p.av_refractory_ms = 200.0;
            }
            Self::AtrialFlutter
            | Self::AtrialFlutter3To1
            | Self::AtrialFlutter4To1
            | Self::AtrialFlutterVariableBlock => {
                p.sa_rate_bpm = 300.0;
                p.av_delay_ms = 100.0;
                p.av_refractory_ms = 150.0;
                p.av_escape_rate_bpm = 0.0;
            }
            Self::AtrialFibrillation
            | Self::AtrialFibrillationRapid
            | Self::AtrialFibrillationSlow => {
                p.sa_rate_bpm = 0.0;
                p.av_conduction_enabled = false;
                p.av_escape_rate_bpm = match self {
                    Self::AtrialFibrillationRapid => 150.0,
                    Self::AtrialFibrillationSlow => 45.0,
                    _ => 80.0,
                };
            }
            Self::SupraventricularTachycardia
            | Self::AvNodalReentrantTachycardia
            | Self::AvReentrantTachycardia
            | Self::JunctionalEscape
            | Self::SinusArrest
            | Self::AcceleratedJunctional
            | Self::JunctionalTachycardia
            | Self::Idioventricular
            | Self::AcceleratedIdioventricular
            | Self::VentricularTachycardia
            | Self::PulselessVentricularTachycardia
            | Self::PolymorphicVentricularTachycardia
            | Self::TorsadesDePointes
            | Self::VentricularFlutter
            | Self::VentricularPaced => {
                p.sa_rate_bpm = 0.0;
                p.av_conduction_enabled = false;
                p.av_escape_rate_bpm = match self {
                    Self::JunctionalEscape | Self::SinusArrest => 45.0,
                    Self::AcceleratedJunctional => 80.0,
                    Self::JunctionalTachycardia => 130.0,
                    Self::Idioventricular => 30.0,
                    Self::AcceleratedIdioventricular => 80.0,
                    Self::VentricularPaced => 70.0,
                    Self::VentricularFlutter => 300.0,
                    Self::TorsadesDePointes | Self::PolymorphicVentricularTachycardia => 220.0,
                    Self::AvNodalReentrantTachycardia => 190.0,
                    Self::AvReentrantTachycardia => 210.0,
                    _ => 180.0,
                };
            }
            Self::FirstDegreeAvBlock => p.av_delay_ms = 280.0,
            Self::MobitzI | Self::MobitzII | Self::AvBlock2To1 | Self::HighGradeAvBlock => {
                p.av_escape_rate_bpm = 0.0;
            }
            Self::CompleteAvBlock | Self::CompleteAvBlockVentricularEscape => {
                p.av_conduction_enabled = false;
                if self == Self::CompleteAvBlockVentricularEscape {
                    p.av_escape_rate_bpm = 30.0;
                }
                if self == Self::CompleteAvBlock {
                    p.sympathetic_gain = 0.5;
                    p.parasympathetic_gain = 0.5;
                }
            }
            Self::Asystole | Self::VentricularFibrillation | Self::FineVentricularFibrillation => {
                p.sa_rate_bpm = 0.0;
                p.av_escape_rate_bpm = 0.0;
                p.av_conduction_enabled = false;
            }
            Self::VentricularStandstill => {
                p.av_escape_rate_bpm = 0.0;
                p.av_conduction_enabled = false;
            }
            Self::WolffParkinsonWhite => p.av_delay_ms = 90.0,
            Self::AtrialPaced | Self::DualChamberPaced => p.sa_rate_bpm = 70.0,
            Self::PrematureAtrialContractions
            | Self::BlockedPrematureAtrialContractions
            | Self::PrematureJunctionalContractions
            | Self::PrematureVentricularContractions
            | Self::VentricularBigeminy
            | Self::VentricularTrigeminy
            | Self::VentricularCouplets
            | Self::VentricularTriplets
            | Self::NonsustainedVentricularTachycardia
            | Self::PulselessElectricalActivity
            | Self::RightBundleBranchBlock
            | Self::LeftBundleBranchBlock
            | Self::LeftAnteriorFascicularBlock
            | Self::LeftPosteriorFascicularBlock => {}
        }
        if self == Self::JunctionalEscape {
            p.av_conduction_enabled = true;
            p.sympathetic_gain = 0.5;
            p.parasympathetic_gain = 0.5;
        }
        if self == Self::Asystole {
            p.sympathetic_gain = 0.5;
            p.parasympathetic_gain = 0.5;
        }
        p
    }

    pub(crate) fn is_af(self) -> bool {
        matches!(
            self,
            Self::AtrialFibrillation | Self::AtrialFibrillationRapid | Self::AtrialFibrillationSlow
        )
    }

    pub(crate) fn is_vf(self) -> bool {
        matches!(
            self,
            Self::VentricularFibrillation | Self::FineVentricularFibrillation
        )
    }

    pub(crate) fn is_flutter(self) -> bool {
        matches!(
            self,
            Self::AtrialFlutter
                | Self::AtrialFlutter3To1
                | Self::AtrialFlutter4To1
                | Self::AtrialFlutterVariableBlock
        )
    }

    pub(crate) fn perfusing(self) -> bool {
        !self.is_vf()
            && !matches!(
                self,
                Self::PulselessElectricalActivity
                    | Self::PulselessVentricularTachycardia
                    | Self::VentricularFlutter
            )
    }
}

/// Reproducible, decorrelated interval variation; no global or wall-clock RNG.
pub(crate) fn irregular(index: u64) -> f64 {
    let mut value = index.wrapping_add(0x9e3779b97f4a7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^= value >> 31;
    (value >> 11) as f64 / (1_u64 << 53) as f64
}
