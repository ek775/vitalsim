# Circulation model

`CirculationModel` is a reduced-order two-compartment systemic circulation.
`HemodynamicParameters` specifies arterial and venous compliances and
unstressed volumes, systemic resistance, and prescribed stroke volume.
`HemodynamicState` specifies initial arterial and venous volumes.
Volumes are in liters, pressures in mmHg, compliances in L/mmHg, resistance
in mmHg·min/L, and flows in L/min.

`CirculationModel::advance(ventricular_activation)` advances one millisecond.
Pressure is the nonnegative stressed volume divided by compliance. Systemic
outflow follows the positive pressure gradient, is capped to avoid pressure
reversal, and transfers volume from the arterial to the venous compartment.
An activation ejects the configured stroke volume, limited by available
venous blood. The total volume is conserved. `set_parameters()` validates the
new properties atomically and preserves volumes; changing them resets the
completed-cycle pressure extrema.

Outputs include compartment pressures and volumes, the latest ejected volume,
and systemic outflow over the last millisecond. Cardiac output is estimated
from ejected volume with a five-second exponential time constant; it is
unavailable before the first beat and decays during arrest. Systolic and
diastolic pressures are extrema of the previous completed beat interval and
are unavailable until the second beat; they may remain stale during arrest.

In a `Patient`, optional [seeded variability](../stochastic/mod.md#patient-pattern-integration)
scales stroke volume per effective ejection without editing baseline parameters
or resetting completed-cycle pressure extrema. Venous-volume limits and
conservation still apply. The standalone `advance()` remains deterministic.

This is not a ventricular filling, contractility, or pulmonary circulation
model. In the coupled patient, systemic outflow approximates pulmonary flow.
The [anatomical graph](./graph.md) is not connected to this model. See
[patient coupling](../patient.md#cardiopulmonary-coupling) for step ordering.
No physiological accuracy has been clinically validated.
