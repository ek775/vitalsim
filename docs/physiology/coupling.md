# Blood gas quantities

`physiology::coupling::BloodGasState` contains oxygen and carbon dioxide
content, their partial pressures, hemoglobin concentration, and oxygen
saturation. The fields use `uom` SI quantity types; `Ratio` is a fraction.
The [respiratory model](./respiratory/model.md) produces these quantities;
they are not pulse-oximeter sensor readings.
