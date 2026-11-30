# Cardiac model

`Rhythm::parameters()` returns editable starting parameters, and
`patient.set_rhythm(Rhythm::...)` selects one without an AI-generated parameter
set. `Rhythm::ALL` lists supported values and `name()` gives the instructor
label. A label can be parsed with `"Normal sinus rhythm".parse::<Rhythm>()`;
parsing is case-insensitive, accepts spaces, hyphens or underscores, and
returns an error for unsupported rhythms rather than guessing. With equal
sympathetic and parasympathetic controls, the initial values are:

| Preset | SA rate bpm | AV escape bpm | AV conduction |
| --- | ---: | ---: | --- |
| `NormalSinus` | 75 | 45 | enabled |
| `SinusBradycardia` | 45 | 45 | enabled |
| `SinusTachycardia` | 130 | 45 | enabled |
| `JunctionalEscape` | 0 | 45 | enabled |
| `CompleteAvBlock` | 75 | 45 | disabled |
| `Asystole` | 0 | 0 | disabled |

Presets use an AV delay of 150 ms, refractory period of 300 ms, and autonomic
gains of 0.5. Autonomic feedback can change the effective SA rate. Applying a
preset resets pacemaker timing and pending conduction, but not elapsed time,
circulation, blood gases, or the previous measured ventricular interval.
The model does not generate ECG morphology, identify arrhythmias, or represent
atrial fibrillation, ventricular tachycardia/fibrillation, ectopy, or reentry.
The named presets are simple deterministic educational starting points, not
validated representations or clinical diagnostic criteria.
