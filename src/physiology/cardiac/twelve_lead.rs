use crate::physiology::InputError;

/// Instantaneous ECG amplitudes in mV, using standard lead names in snake_case.
/// Default is an all-zero signal, not a modeled normal ECG.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TwelveLead {
    pub i: f64,
    pub ii: f64,
    pub iii: f64,
    pub avr: f64,
    pub avl: f64,
    pub avf: f64,
    pub v1: f64,
    pub v2: f64,
    pub v3: f64,
    pub v4: f64,
    pub v5: f64,
    pub v6: f64,
}

impl TwelveLead {
    pub(crate) fn validate(&self) -> Result<(), InputError> {
        for (field, value) in [
            ("twelve_lead.i", self.i),
            ("twelve_lead.ii", self.ii),
            ("twelve_lead.iii", self.iii),
            ("twelve_lead.avr", self.avr),
            ("twelve_lead.avl", self.avl),
            ("twelve_lead.avf", self.avf),
            ("twelve_lead.v1", self.v1),
            ("twelve_lead.v2", self.v2),
            ("twelve_lead.v3", self.v3),
            ("twelve_lead.v4", self.v4),
            ("twelve_lead.v5", self.v5),
            ("twelve_lead.v6", self.v6),
        ] {
            if !value.is_finite() {
                return Err(InputError { field });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_each_named_lead_and_accepts_negative_amplitudes() {
        let leads = TwelveLead {
            i: -1.0,
            ii: -2.0,
            iii: -3.0,
            avr: -4.0,
            avl: -5.0,
            avf: -6.0,
            v1: -7.0,
            v2: -8.0,
            v3: -9.0,
            v4: -10.0,
            v5: -11.0,
            v6: -12.0,
        };
        assert!(leads.validate().is_ok());
        type LeadAccessor = fn(&mut TwelveLead) -> &mut f64;
        let fields: [(&str, LeadAccessor); 12] = [
            ("twelve_lead.i", |leads| &mut leads.i),
            ("twelve_lead.ii", |leads| &mut leads.ii),
            ("twelve_lead.iii", |leads| &mut leads.iii),
            ("twelve_lead.avr", |leads| &mut leads.avr),
            ("twelve_lead.avl", |leads| &mut leads.avl),
            ("twelve_lead.avf", |leads| &mut leads.avf),
            ("twelve_lead.v1", |leads| &mut leads.v1),
            ("twelve_lead.v2", |leads| &mut leads.v2),
            ("twelve_lead.v3", |leads| &mut leads.v3),
            ("twelve_lead.v4", |leads| &mut leads.v4),
            ("twelve_lead.v5", |leads| &mut leads.v5),
            ("twelve_lead.v6", |leads| &mut leads.v6),
        ];
        for (field, accessor) in fields {
            for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
                let mut invalid = leads;
                *accessor(&mut invalid) = value;
                assert_eq!(invalid.validate().unwrap_err().field, field);
            }
        }
    }
}
