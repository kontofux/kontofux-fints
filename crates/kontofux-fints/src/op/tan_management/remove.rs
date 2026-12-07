//! The removal of TAN media [PINTAN C.3.4.4, E.2.3.4]: `HKTML` 2 or 1. An order like the
//! registration: an answer that is lost leaves it in doubt.

use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::sealed;
use crate::types::TanMediumName;
use crate::v3::segment::element::An;
use crate::v3::segment::pintan::{Hktml, HktmlV1, HktmlV2, MediumRemoval, TanMediumClass};
use crate::v3::segment::{EncodeError, Family};

/// What [`RemoveTanMedium`] does ("Deaktivieren/Löschen").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Removal {
    /// The medium goes from "aktiv" to "verfügbar"; it can be activated
    /// again.
    Deactivate,
    /// The medium is removed from the list. Irrevocable.
    Delete,
}

/// Which medium [`RemoveTanMedium`] removes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Medium {
    Mobile(TanMediumName),
    Generator,
    List(String),
}

/// Deactivates or deletes a TAN medium (`HKTML`) [PINTAN C.3.4.4.1].
///
/// The standard asks the client to warn the user before the last medium
/// it knows of is removed; that is the application's dialogue, this
/// operation does not refuse it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveTanMedium {
    medium: Medium,
    removal: Removal,
}

impl RemoveTanMedium {
    /// The mobile phone registered as `name` (class `M`).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints_testkit::bank::{MockBank, Scenario};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let bank = MockBank::new(Scenario::new());
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// use kontofux_fints::op::{Removal, RemoveTanMedium};
    ///
    /// let step = access.execute(&credentials, RemoveTanMedium::mobile(fixtures::tan_medium(), Removal::Delete))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn mobile(name: TanMediumName, removal: Removal) -> Self {
        Self { medium: Medium::Mobile(name), removal }
    }

    /// The active combination of TAN generator and card (class `G`).
    pub fn generator(removal: Removal) -> Self {
        Self { medium: Medium::Generator, removal }
    }

    /// The TAN list `number` (class `L`).
    pub fn list(number: &str, removal: Removal) -> Self {
        Self { medium: Medium::List(number.to_owned()), removal }
    }

    /// What is done to the medium.
    pub fn removal(&self) -> Removal {
        self.removal
    }
}

impl sealed::Sealed for RemoveTanMedium {}

impl Operation for RemoveTanMedium {
    type Output = ();
    const KIND: OperationKind = OperationKind::RemoveTanMedium;

    /// `HKTML` 2, or 1, the highest version both sides support, naming the
    /// medium as its class requires, as an order [PINTAN C.3.4.4.1 a),
    /// E.2.3.4.1 a)].
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let version = cx.version::<Hktml>()?;
        let removal = match self.removal {
            Removal::Deactivate => MediumRemoval::Deactivate,
            Removal::Delete => MediumRemoval::Delete,
        };
        let (class, list_number, name) = match &self.medium {
            Medium::Mobile(name) => (TanMediumClass::Mobile, None, Some(name.clone())),
            Medium::Generator => (TanMediumClass::Generator, None, None),
            Medium::List(number) => {
                let number =
                    An::new(number).map_err(|_| Error::Invalid(EncodeError::Invalid { field: "list_number" }))?;
                (TanMediumClass::List, Some(number), None)
            }
        };
        let plan = Plan::new(Hktml::ID);
        Ok(match version {
            1 => plan.segment(HktmlV1 { class, list_number, name, removal }),
            _ => plan.segment(HktmlV2 { class, list_number, name, removal }),
        })
    }

    /// No data segments [PINTAN C.3.4.4.1 b)].
    fn output(_answer: &mut AnswerCx<'_, '_>) -> Result<(), Error> {
        Ok(())
    }
}
