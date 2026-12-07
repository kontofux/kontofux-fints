//! Mobile phones for mobileTAN [PINTAN C.3.4]: `HKMTR` (or `HKMTS`),
//! `HKMTF`, `HKMTA` (or `HKMTB`) 3; the removal of TAN media is `remove`.
//!
//! Every one of them is an order: it changes how the user authenticates,
//! and an answer that is lost leaves it in doubt.
//!
//! A bank may offer the registration and the change under two identifiers
//! with different parameters, and the UPD say which one the user may use
//! [PINTAN C.3.4.1.1, C.3.4.3.1]: the one the UPD permit is sent; where
//! they permit both or neither, the primary one (`HKMTR`, `HKMTA`).

use std::fmt;

use zeroize::Zeroizing;

use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, NotOffered};
use crate::feedback::ReturnCode;
use crate::op::address::kti;
use crate::sealed;
use crate::types::{AccountRef, SegmentId, TanMediumName};
use crate::v3::segment::element::{An, SecretAn};
use crate::v3::segment::group::Kti;
use crate::v3::segment::pintan::{
    HimtasV3, HimtbsV3, HimtrsV3, HimtssV3, HkmtaV3, HkmtbV3, Hkmtf, HkmtfV1, HkmtfV3, HkmtrV3, HkmtsV3,
    MobileParameters, TanMediumClass,
};
use crate::v3::segment::{EncodeError, Family, Segment};

/// 3939 "mobileTAN-Freischaltung erforderlich. SMS-Freischaltcode wurde
/// versendet", 3942 "Freischaltung einer Mobilfunkverbindung zwingend
/// erforderlich" [Codes B.3]: activate the phone with `HKMTF`.
const ACTIVATION_REQUIRED: [ReturnCode; 2] =
    [ReturnCode::MOBILE_ACTIVATION_REQUIRED, ReturnCode::MOBILE_ACTIVATION_FORCED];

/// The phone number as the bank takes it: "Es sind nur Ziffern inklusive
/// führender Nullen erlaubt und es gilt die nationale Schreibweise, z. B.
/// 0170/1234567 oder (0170) 1234567" [PINTAN C.3.4.1.1]. The separators of
/// that notation are dropped, any other character is refused.
fn phone_number(phone: &str) -> Result<An<35>, Error> {
    let invalid = || Error::Invalid(EncodeError::Invalid { field: "phone" });
    let separator = |character: char| matches!(character, '/' | '(' | ')' | ' ');
    if phone.chars().any(|character| !character.is_ascii_digit() && !separator(character)) {
        return Err(invalid());
    }
    let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return Err(invalid());
    }
    An::new(&digits).map_err(|_| Error::Invalid(EncodeError::TooLong { field: "phone", max: 35 }))
}

/// Which of the two identifiers of a transaction to send: the one the bank
/// offers in version 3 and, where it offers both, the one the UPD permit
/// for one of the user's accounts; the primary one otherwise.
fn identifier(cx: &PlanCx<'_>, primary: SegmentId, second: SegmentId) -> Result<SegmentId, Error> {
    let offered = |id| cx.state().bank().is_some_and(|bank| bank.catalog().versions(id).any(|version| version == 3));
    let permitted =
        |id| cx.state().user().is_some_and(|user| user.accounts().iter().any(|account| account.permits(id)));
    match (offered(primary), offered(second)) {
        (true, true) if permitted(second) && !permitted(primary) => Ok(second),
        (true, _) => Ok(primary),
        (false, true) => Ok(second),
        (false, false) => Err(Error::NotOffered(NotOffered::Transaction { segment: primary })),
    }
}

/// The parameters of a registration or change: "SMS-Abbuchungskonto
/// erforderlich", "Zustimmung zur Kontaktaufnahme unterstützt"; both `N`
/// where the bank sent none.
fn mobile_parameters(parameters: Option<MobileParameters>) -> MobileParameters {
    parameters.unwrap_or(MobileParameters { sms_account_required: false, contact_consent_supported: false })
}

/// The account for the SMS fees and the consent to contact, as the
/// parameters require them: the account is mandatory where "SMS-
/// Abbuchungskonto erforderlich" = J; the consent is mandatory where
/// "Zustimmung zur Kontaktaufnahme unterstützt" = J, and its absence means
/// N, which is then sent [PINTAN C.3.4.1.1 a)].
fn charging(
    sms_account: Option<&AccountRef>,
    contact_allowed: Option<bool>,
    parameters: &MobileParameters,
    cx: &PlanCx<'_>,
) -> Result<(Option<Kti>, Option<bool>), Error> {
    let account = sms_account.map(|account| kti(account, cx)).transpose()?;
    if parameters.sms_account_required && account.is_none() {
        return Err(Error::Invalid(EncodeError::Missing { field: "sms_account" }));
    }
    let contact =
        if parameters.contact_consent_supported { Some(contact_allowed.unwrap_or(false)) } else { contact_allowed };
    Ok((account, contact))
}

/// What the bank made of a registration or change: whether the phone must
/// be activated with a code.
fn registration(answer: &AnswerCx<'_, '_>) -> MobileRegistration {
    let activation_required = ACTIVATION_REQUIRED.iter().any(|code| answer.feedback.contains(*code));
    MobileRegistration { activation_required }
}

/// Registers a mobile phone number for mobileTAN under a medium name
/// (`HKMTR`) [PINTAN C.3.4.1.1].
///
/// The number is given in national notation with the digits agreed with
/// the bank (for example `01701234567`); a number with other characters is
/// refused before sending. Where the bank's parameters require it, the
/// request names the account the SMS fees are charged to
/// ([`Self::charge_sms_to`]) and whether the bank may contact the user
/// through the phone ([`Self::allow_contact`]; not given means no).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterMobile {
    name: TanMediumName,
    phone: String,
    sms_account: Option<AccountRef>,
    contact_allowed: Option<bool>,
}

impl RegisterMobile {
    /// Registers `phone` as the medium `name`.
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
    /// use kontofux_fints::op::RegisterMobile;
    ///
    /// let step = access.execute(&credentials, RegisterMobile::new(fixtures::tan_medium(), "+49 151 0000000"))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(name: TanMediumName, phone: &str) -> Self {
        Self { name, phone: phone.to_owned(), sms_account: None, contact_allowed: None }
    }

    /// The account the SMS fees are charged to ("SMS-Abbuchungskonto").
    #[must_use]
    pub fn charge_sms_to(mut self, account: impl Into<AccountRef>) -> Self {
        self.sms_account = Some(account.into());
        self
    }

    /// Whether the bank may contact the user through the phone
    /// ("Kontaktaufnahme durch Kreditinstitut erlaubt").
    #[must_use]
    pub fn allow_contact(mut self, allowed: bool) -> Self {
        self.contact_allowed = Some(allowed);
        self
    }

    /// The medium name.
    pub fn name(&self) -> &TanMediumName {
        &self.name
    }
}

impl sealed::Sealed for RegisterMobile {}

impl Operation for RegisterMobile {
    type Output = MobileRegistration;
    const KIND: OperationKind = OperationKind::RegisterMobile;

    /// `HKMTR` (or `HKMTS`) 3 with class `M`, as an order [PINTAN
    /// C.3.4.1.1 a)].
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let phone = phone_number(&self.phone)?;
        let id = identifier(cx, HkmtrV3::ID, HkmtsV3::ID)?;
        let primary = id == HkmtrV3::ID;
        let parameters = match primary {
            true => cx.parameters::<HimtrsV3>().map(|himtrs| himtrs.parameters),
            false => cx.parameters::<HimtssV3>().map(|himtss| himtss.parameters),
        };
        let (sms_account, contact_allowed) =
            charging(self.sms_account.as_ref(), self.contact_allowed, &mobile_parameters(parameters), cx)?;
        let (class, name) = (TanMediumClass::Mobile, self.name.clone());
        let plan = Plan::new(id);
        Ok(match primary {
            true => plan.segment(HkmtrV3 { class, phone, name, sms_account, contact_allowed }),
            false => plan.segment(HkmtsV3 { class, phone, name, sms_account, contact_allowed }),
        })
    }

    /// No data segments; 3939 asks for the activation [PINTAN C.3.4.1.1
    /// b), C.3.4.2.1 b)].
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<MobileRegistration, Error> {
        Ok(registration(answer))
    }
}

/// What the bank made of a registered or changed phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MobileRegistration {
    activation_required: bool,
}

impl MobileRegistration {
    /// Whether the phone must be activated with a code the bank sent by
    /// another way (return code 3939, "SMS-Freischaltcode wurde versendet"):
    /// continue with [`ActivateMobile`].
    pub fn activation_required(&self) -> bool {
        self.activation_required
    }
}

/// Activates a registered phone with the code the bank sent by SMS or
/// letter ("Freischaltcode", `HKMTF`) [PINTAN C.3.4.2.1].
///
/// The code is kept in memory that is erased on drop and is never
/// printed.
pub struct ActivateMobile {
    name: TanMediumName,
    code: Zeroizing<String>,
}

impl ActivateMobile {
    /// Activates the medium `name` with `activation_code`.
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
    /// use kontofux_fints::op::ActivateMobile;
    ///
    /// let step = access.execute(&credentials, ActivateMobile::new(fixtures::tan_medium(), "123456"))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(name: TanMediumName, activation_code: &str) -> Self {
        Self { name, code: Zeroizing::new(activation_code.to_owned()) }
    }

    /// The medium name.
    pub fn name(&self) -> &TanMediumName {
        &self.name
    }
}

impl fmt::Debug for ActivateMobile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let _ = &self.code;
        f.debug_struct("ActivateMobile").field("name", &self.name).field("code", &"<secret>").finish()
    }
}

impl sealed::Sealed for ActivateMobile {}

impl Operation for ActivateMobile {
    type Output = ();
    const KIND: OperationKind = OperationKind::ActivateMobile;

    /// `HKMTF` 3 with class `M` and the code, or `HKMTF` 1 with the
    /// medium name and a code of at most eight characters, the highest
    /// version both sides support, as an order [PINTAN C.3.4.2.1 a),
    /// E.2.3.2.1 a)].
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let invalid = |_| Error::Invalid(EncodeError::Invalid { field: "activation_code" });
        let (name, plan) = (self.name.clone(), Plan::new(Hkmtf::ID));
        Ok(match cx.version::<Hkmtf>()? {
            1 => plan.segment(HkmtfV1 { name, activation_code: SecretAn::new(&self.code).map_err(invalid)? }),
            _ => {
                let activation_code = SecretAn::new(&self.code).map_err(invalid)?;
                plan.segment(HkmtfV3 { class: TanMediumClass::Mobile, name, activation_code })
            }
        })
    }

    /// No data segments [PINTAN C.3.4.2.1 b)].
    fn output(_answer: &mut AnswerCx<'_, '_>) -> Result<(), Error> {
        Ok(())
    }
}

/// Changes a registered, activated phone: its number and its medium name
/// (`HKMTA`) [PINTAN C.3.4.3.1].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeMobile {
    old_name: TanMediumName,
    new_name: TanMediumName,
    phone: String,
    sms_account: Option<AccountRef>,
    contact_allowed: Option<bool>,
}

impl ChangeMobile {
    /// The medium `old_name` becomes `new_name` with the number `phone`.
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
    /// use kontofux_fints::op::ChangeMobile;
    ///
    /// use kontofux_fints::types::TanMediumName;
    ///
    /// let new_name = TanMediumName::new("Zweithandy")?;
    /// let step = access.execute(&credentials, ChangeMobile::new(fixtures::tan_medium(), new_name, "+49 151 0000001"))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(old_name: TanMediumName, new_name: TanMediumName, phone: &str) -> Self {
        Self { old_name, new_name, phone: phone.to_owned(), sms_account: None, contact_allowed: None }
    }

    /// The account the SMS fees are charged to.
    #[must_use]
    pub fn charge_sms_to(mut self, account: impl Into<AccountRef>) -> Self {
        self.sms_account = Some(account.into());
        self
    }

    /// Whether the bank may contact the user through the phone.
    #[must_use]
    pub fn allow_contact(mut self, allowed: bool) -> Self {
        self.contact_allowed = Some(allowed);
        self
    }
}

impl sealed::Sealed for ChangeMobile {}

impl Operation for ChangeMobile {
    type Output = MobileRegistration;
    const KIND: OperationKind = OperationKind::ChangeMobile;

    /// `HKMTA` (or `HKMTB`) 3 with class `M`, as an order [PINTAN
    /// C.3.4.3.1 a)].
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let phone = phone_number(&self.phone)?;
        let id = identifier(cx, HkmtaV3::ID, HkmtbV3::ID)?;
        let primary = id == HkmtaV3::ID;
        let parameters = match primary {
            true => cx.parameters::<HimtasV3>().map(|himtas| himtas.parameters),
            false => cx.parameters::<HimtbsV3>().map(|himtbs| himtbs.parameters),
        };
        let (sms_account, contact_allowed) =
            charging(self.sms_account.as_ref(), self.contact_allowed, &mobile_parameters(parameters), cx)?;
        let (class, old_name, new_name) = (TanMediumClass::Mobile, self.old_name.clone(), self.new_name.clone());
        let plan = Plan::new(id);
        Ok(match primary {
            true => plan.segment(HkmtaV3 { class, phone, old_name, new_name, sms_account, contact_allowed }),
            false => plan.segment(HkmtbV3 { class, phone, old_name, new_name, sms_account, contact_allowed }),
        })
    }

    /// No data segments; 3939 asks for the activation [PINTAN C.3.4.3.1
    /// b)].
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<MobileRegistration, Error> {
        Ok(registration(answer))
    }
}
