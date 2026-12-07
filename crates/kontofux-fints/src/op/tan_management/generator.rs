//! TAN generators (chipTAN) as far as the user only types values [PINTAN
//! C.3.2, C.3.3]: activating a card for TAN generation (`HKTAU` 3 or 1) and
//! synchronising its counter (`HKTSY` 1).

use std::fmt;

use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, NotOffered};
use crate::op::address::kti;
use crate::sealed;
use crate::types::{AccountRef, Date, Tan};
use crate::v3::segment::element::{An, Num};
use crate::v3::segment::pintan::{
    ActivationParameters, ActivationParametersV1, CardId, HitausV1, HitausV3, HitsysV1, Hktau, HktauV1, HktauV3,
    HktsyV1, SyncParameters, TanMediumClass,
};
use crate::v3::segment::{EncodeError, Family, Segment};

/// A copy of `tan` for the segment, erased with it.
fn copy(tan: &Tan) -> Tan {
    Tan::new(tan.expose().to_owned())
}

/// A value typed by the user as an element, or [`Error::Invalid`] naming
/// `field`.
fn element<const N: usize>(value: &str, field: &'static str) -> Result<An<N>, Error> {
    An::new(value).map_err(|_| Error::Invalid(EncodeError::Invalid { field }))
}

/// A number typed by the user as an element, or [`Error::Invalid`] naming
/// `field`.
fn number<const N: usize>(value: u64, field: &'static str) -> Result<Num<N>, Error> {
    Num::new(value).map_err(|_| Error::Invalid(EncodeError::Invalid { field }))
}

/// `value` where `wanted`; refused as missing where wanted and absent, and
/// as not allowed where present but not wanted ("M: ... (BPD) = J, N:
/// sonst").
fn as_required<T>(value: Option<T>, wanted: bool, field: &'static str) -> Result<Option<T>, Error> {
    match (value, wanted) {
        (None, true) => Err(Error::Invalid(EncodeError::Missing { field })),
        (Some(_), false) => Err(Error::Invalid(EncodeError::NotAllowed { field })),
        (value, _) => Ok(value),
    }
}

/// Activates a card as the user's TAN generator, or switches to a
/// follow-up card ("TAN-Medium an- bzw. ummelden", `HKTAU` 3, class `G`)
/// [PINTAN C.3.2].
///
/// What the request must name is the bank's choice (`HITAUS`): the card
/// sequence number, an account, and a counter (ATC) with a TAN the
/// generator shows as confirmation ([`Self::confirmed_by`]). A request
/// without what the bank requires is refused before sending.
pub struct ActivateTanGenerator {
    card_number: String,
    card_sequence: Option<String>,
    card_kind: Option<u8>,
    account: Option<AccountRef>,
    valid: (Option<Date>, Option<Date>),
    confirmation: Option<(u32, Tan)>,
}

impl ActivateTanGenerator {
    /// Activates the card with this number ("Kartennummer").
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
    /// use kontofux_fints::op::ActivateTanGenerator;
    ///
    /// let step = access.execute(&credentials, ActivateTanGenerator::card("5109972014"))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn card(card_number: &str) -> Self {
        Self {
            card_number: card_number.to_owned(),
            card_sequence: None,
            card_kind: None,
            account: None,
            valid: (None, None),
            confirmation: None,
        }
    }

    /// The card's sequence number ("Kartenfolgenummer").
    #[must_use]
    pub fn sequence(mut self, sequence: &str) -> Self {
        self.card_sequence = Some(sequence.to_owned());
        self
    }

    /// The kind of card, one of those the bank lists ("Kartenart"); refused
    /// where the bank does not ask for it, and with `HKTAU` 1.
    #[must_use]
    pub fn card_kind(mut self, kind: u8) -> Self {
        self.card_kind = Some(kind);
        self
    }

    /// The account the card belongs to. `HKTAU` 1 has no such element: a
    /// bank that offers only that version does not get it.
    #[must_use]
    pub fn account(mut self, account: impl Into<AccountRef>) -> Self {
        self.account = Some(account.into());
        self
    }

    /// The card's validity as printed on it ("gültig ab", "gültig bis"); a
    /// card's `MM/JJ` is the last day of that month [PINTAN C.3.2]. Like the
    /// account, not sent with `HKTAU` 1 [PINTAN E.2.2.1].
    #[must_use]
    pub fn valid(mut self, from: Option<Date>, until: Option<Date>) -> Self {
        self.valid = (from, until);
        self
    }

    /// The counter (ATC) and the TAN the generator shows, where the bank
    /// requires them ("Eingabe von ATC und TAN erforderlich").
    #[must_use]
    pub fn confirmed_by(mut self, atc: u32, tan: Tan) -> Self {
        self.confirmation = Some((atc, tan));
        self
    }
}

impl fmt::Debug for ActivateTanGenerator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let _ = (&self.card_number, &self.account, &self.valid);
        f.debug_struct("ActivateTanGenerator")
            .field("card_sequence", &self.card_sequence)
            .field("card_kind", &self.card_kind)
            .field("confirmation", &self.confirmation.as_ref().map(|(atc, _)| (atc, "<secret>")))
            .finish_non_exhaustive()
    }
}

impl sealed::Sealed for ActivateTanGenerator {}

impl Operation for ActivateTanGenerator {
    type Output = ();
    const KIND: OperationKind = OperationKind::ActivateTanGenerator;

    /// `HKTAU` 3, or 1, the highest version both sides support, with class
    /// `G`, as an order; what the request names follows `HITAUS` of that
    /// version [PINTAN C.3.2 a), c), E.2.2.1 a), c)].
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let not_offered = || Error::NotOffered(NotOffered::Transaction { segment: Hktau::ID });
        let plan = Plan::new(Hktau::ID);
        if cx.version::<Hktau>()? == 1 {
            let parameters = cx.parameters::<HitausV1>().map(|hitaus| hitaus.parameters).ok_or_else(not_offered)?;
            return Ok(plan.segment(self.first_version(&parameters)?));
        }
        let parameters = cx.parameters::<HitausV3>().map(|hitaus| hitaus.parameters).ok_or_else(not_offered)?;
        Ok(plan.segment(self.segment(&parameters, cx)?))
    }

    /// "Allgemeine Kreditinstitutsnachricht ohne Datensegmente" [PINTAN
    /// C.3.2 b)].
    fn output(_answer: &mut AnswerCx<'_, '_>) -> Result<(), Error> {
        Ok(())
    }
}

/// "Kartenart": O where "Eingabe Kartenart zulässig" = J, N otherwise, and
/// one of "Zulässige Kartenart" [PINTAN C.3.2 a), D].
fn card_kind(kind: u8, parameters: &ActivationParameters) -> Result<Num<2>, Error> {
    if !parameters.card_kind_allowed {
        return Err(Error::Invalid(EncodeError::NotAllowed { field: "card_kind" }));
    }
    let kind = number::<2>(u64::from(kind), "card_kind")?;
    if parameters.card_kinds.contains(&kind) {
        Ok(kind)
    } else {
        Err(Error::Invalid(EncodeError::Invalid { field: "card_kind" }))
    }
}

impl ActivateTanGenerator {
    /// The segment, with what `parameters` require and allow.
    fn segment(&self, parameters: &ActivationParameters, cx: &PlanCx<'_>) -> Result<HktauV3, Error> {
        let sequence = self.card_sequence.as_deref().map(|sequence| element::<30>(sequence, "card_sequence"));
        let card_sequence = as_required(sequence.transpose()?, parameters.card_sequence_input, "card_sequence")?;
        let card_kind = self.card_kind.map(|kind| card_kind(kind, parameters)).transpose()?;
        let account = self.account.as_ref().map(|account| kti(account, cx)).transpose()?;
        if parameters.account_required && account.is_none() {
            return Err(Error::Invalid(EncodeError::Missing { field: "account" }));
        }
        let confirmation = as_required(self.confirmation.as_ref(), parameters.atc_and_tan_required, "atc")?;
        let atc = confirmation.map(|(atc, _)| number::<5>(u64::from(*atc), "atc")).transpose()?;
        Ok(HktauV3 {
            class: TanMediumClass::Generator,
            card_number: Some(element::<30>(&self.card_number, "card_number")? as CardId),
            card_sequence,
            card_kind,
            account,
            valid_from: self.valid.0,
            valid_until: self.valid.1,
            iccsn: None,
            list_number: None,
            atc,
            tan: confirmation.map(|(_, tan)| copy(tan)),
        })
    }
}

impl ActivateTanGenerator {
    /// The segment in version 1, with what `parameters` require
    /// [PINTAN E.2.2.1 a)]. The version has no card kind: one named is
    /// refused, as where version 3 does not allow it. Account and validity
    /// are optional where version 3 has them and absent from version 1,
    /// so they are left out.
    fn first_version(&self, parameters: &ActivationParametersV1) -> Result<HktauV1, Error> {
        if self.card_kind.is_some() {
            return Err(Error::Invalid(EncodeError::NotAllowed { field: "card_kind" }));
        }
        let sequence = self.card_sequence.as_deref().map(|sequence| element::<30>(sequence, "card_sequence"));
        let card_sequence = as_required(sequence.transpose()?, parameters.card_sequence_input, "card_sequence")?;
        let confirmation = as_required(self.confirmation.as_ref(), parameters.atc_and_tan_required, "atc")?;
        Ok(HktauV1 {
            class: TanMediumClass::Generator,
            card_number: Some(element::<30>(&self.card_number, "card_number")?),
            card_sequence,
            list_number: None,
            atc: confirmation.map(|(atc, _)| number::<5>(u64::from(*atc), "atc")).transpose()?,
            tan: confirmation.map(|(_, tan)| copy(tan)),
        })
    }
}

/// Synchronises a TAN generator whose counter drifted too far from the
/// bank's (`HKTSY`) [PINTAN C.3.3]: the user shows the current counter
/// (ATC) on the generator and types it with the TAN shown alongside.
///
/// The bank asks for it with return code 3931 or 3933 ("TAN-Generator
/// gesperrt, Synchronisierung erforderlich"); since the generator cannot
/// produce a TAN the bank accepts, it runs without strong authentication in
/// a dialog of its own (`Dialog::open_for` of the engine)
/// [PINTAN B.4.3.1.4].
pub struct SynchronizeTanGenerator {
    atc: u32,
    tan: Tan,
    card: Option<(String, Option<String>)>,
}

impl SynchronizeTanGenerator {
    /// Synchronises with the counter `atc` and the TAN shown with it.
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
    /// use kontofux_fints::op::SynchronizeTanGenerator;
    ///
    /// let step = access.manage(&credentials, SynchronizeTanGenerator::new(1234, fixtures::tan()))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(atc: u32, tan: Tan) -> Self {
        Self { atc, tan, card: None }
    }

    /// The card, where the bank asks for it ("Eingabe der Kartennummer",
    /// "Eingabe der Kartenfolgenummer").
    #[must_use]
    pub fn card(mut self, number: &str, sequence: Option<&str>) -> Self {
        self.card = Some((number.to_owned(), sequence.map(str::to_owned)));
        self
    }
}

impl fmt::Debug for SynchronizeTanGenerator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let _ = (&self.tan, &self.card);
        f.debug_struct("SynchronizeTanGenerator").field("atc", &self.atc).field("tan", &"<secret>").finish()
    }
}

impl sealed::Sealed for SynchronizeTanGenerator {}

impl Operation for SynchronizeTanGenerator {
    type Output = ();
    const KIND: OperationKind = OperationKind::SynchronizeTanGenerator;

    /// `HKTSY` 1 with counter, TAN and the card where `HITSYS` asks for it,
    /// as an order [PINTAN C.3.3 a), c)].
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.offered::<HktsyV1>()?;
        let parameters = cx.parameters::<HitsysV1>().map(|hitsys| hitsys.parameters);
        let parameters = parameters.unwrap_or(SyncParameters { card_number_input: false, card_sequence_input: false });
        Ok(Plan::new(HktsyV1::ID).segment(self.segment(&parameters)?))
    }

    /// "Allgemeine Kreditinstitutsnachricht ohne Datensegmente" [PINTAN
    /// C.3.3 b)].
    fn output(_answer: &mut AnswerCx<'_, '_>) -> Result<(), Error> {
        Ok(())
    }
}

impl SynchronizeTanGenerator {
    /// The segment, naming the card where `parameters` require it.
    fn segment(&self, parameters: &SyncParameters) -> Result<HktsyV1, Error> {
        let (card, sequence) = match &self.card {
            Some((card, sequence)) => (Some(card.as_str()), sequence.as_deref()),
            None => (None, None),
        };
        let card_number = as_required(card, parameters.card_number_input, "card_number")?;
        let card_sequence = as_required(sequence, parameters.card_sequence_input, "card_sequence")?;
        Ok(HktsyV1 {
            atc: number::<5>(u64::from(self.atc), "atc")?,
            tan: copy(&self.tan),
            card_number: card_number.map(|card| element::<30>(card, "card_number")).transpose()?,
            card_sequence: card_sequence.map(|card| element::<30>(card, "card_sequence")).transpose()?,
        })
    }
}
