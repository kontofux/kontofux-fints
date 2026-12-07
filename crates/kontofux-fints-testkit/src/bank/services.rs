//! The account services of the mock bank: electronic statements with
//! their overview and acknowledgement [Messages C.2.1.1.3, C.2.1.1.4,
//! C.2.5, C.9.4], PIN management [PINTAN C.1, C.2] and TAN-medium
//! management [PINTAN C.3]. What the scenario holds, the builder methods
//! that set it, and what the bank recorded ([`ServicesLog`]).

use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::types::{Date, Iban, TanMediumName};

use super::scenario::Scenario;
use super::tan::MockTanMedium;
use crate::fixtures;

/// One electronic statement the bank holds for an account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockElectronicStatement {
    pub(crate) iban: Iban,
    pub(crate) number: u32,
    pub(crate) year: u16,
    pub(crate) document: Vec<u8>,
    pub(crate) period: (Date, Date),
    pub(crate) file_name: Option<String>,
    pub(crate) receipt_code: Option<Vec<u8>>,
    pub(crate) fetched: bool,
}

impl MockElectronicStatement {
    /// Statement `number` of 2026 for the account `iban`, a document of
    /// `document` (a PDF for `HKEKP`), covering November 2026, not fetched
    /// yet, without a receipt code.
    pub fn new(iban: Iban, number: u32, document: Vec<u8>) -> Self {
        Self {
            iban,
            number,
            year: 2026,
            document,
            period: (fixtures::date(11, 1), fixtures::date(11, 30)),
            file_name: None,
            receipt_code: None,
            fetched: false,
        }
    }

    /// The year the number counts in (default 2026).
    #[must_use]
    pub fn year(mut self, year: u16) -> Self {
        self.year = year;
        self
    }

    /// The period the statement covers.
    #[must_use]
    pub fn period(mut self, start: Date, end: Date) -> Self {
        self.period = (start, end);
        self
    }

    /// The bank's file name of the document ("Dateiname", HIEKP 2).
    #[must_use]
    pub fn file_name(mut self, name: &str) -> Self {
        self.file_name = Some(name.to_owned());
        self
    }

    /// The bank's "Quittungscode" sent with the statement and expected back
    /// in the acknowledgement.
    #[must_use]
    pub fn receipt_code(mut self, code: &[u8]) -> Self {
        self.receipt_code = Some(code.to_vec());
        self
    }

    /// The statement was fetched before (and acknowledged, where the bank
    /// requires acknowledgements: the overview reports "Quittiert"): the
    /// overview lists it, a request for new statements does not deliver
    /// it, a request by its number does.
    #[must_use]
    pub fn fetched(mut self) -> Self {
        self.fetched = true;
        self
    }
}

/// What the scenario says about the account services.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct MockServices {
    pub(crate) statements: Vec<MockElectronicStatement>,
    pub(crate) statements_per_page: Option<usize>,
    pub(crate) receipt_required: bool,
    pub(crate) pdf_base64: bool,
    pub(crate) pin_change_required: bool,
    pub(crate) pin_locked: bool,
    pub(crate) generator_out_of_sync: bool,
    pub(crate) activation_code: Option<String>,
    pub(crate) sms_account_required: bool,
    pub(crate) contact_consent_supported: bool,
    pub(crate) generator_confirmation_required: bool,
    pub(crate) login_warnings: Vec<(ReturnCode, String)>,
    pub(crate) management_sca: bool,
}

impl Scenario {
    /// An electronic statement the bank holds (default: none; the bank
    /// answers 3010, "no entries").
    #[must_use]
    pub fn electronic_statement(mut self, statement: MockElectronicStatement) -> Self {
        self.services.statements.push(statement);
        self
    }

    /// The bank delivers at most `statements` electronic statements per
    /// answer and continues with a touchdown point (default: all at once)
    /// [Formals B.6.3].
    #[must_use]
    pub fn electronic_statements_per_page(mut self, statements: usize) -> Self {
        self.services.statements_per_page = Some(statements);
        self
    }

    /// Whether every fetched statement must be acknowledged ("Quittierung
    /// benötigt" in HIEKAS, HIEKPS, HIECAS; default: no). The bank records
    /// the acknowledgements and refuses one that does not follow the answer
    /// that delivered the statement [Messages C.9.4].
    #[must_use]
    pub fn statement_receipts(mut self, required: bool) -> Self {
        self.services.receipt_required = required;
        self
    }

    /// Whether the bank sends PDF statements base64 encoded ("base64
    /// kodiert" in HIEKPS 2; default: no) [Messages C.2.5.2].
    #[must_use]
    pub fn pdf_base64(mut self, encoded: bool) -> Self {
        self.services.pdf_base64 = encoded;
        self
    }

    /// The bank forces a PIN change: every login is answered with 3916
    /// ("PIN muss ... zwangsweise geändert werden") and admits nothing but
    /// a PIN change, which it accepts only in a dialog of its own whose
    /// initialisation names `HKPAE` [PINTAN B.4.3.1.2].
    #[must_use]
    pub fn pin_change_required(mut self) -> Self {
        self.services.pin_change_required = true;
        self
    }

    /// The PIN is locked (9930 at every login), but the bank admits a
    /// dialog with it that only lifts the lock (`HKPSA` with PIN and TAN)
    /// [PINTAN C.2.3].
    #[must_use]
    pub fn pin_locked(mut self) -> Self {
        self.services.pin_locked = true;
        self
    }

    /// The user's TAN generator is out of step: the bank refuses TANs with
    /// 3931 until it is synchronised (`HKTSY`, in a dialog of its own whose
    /// initialisation names `HKTSY`) [PINTAN B.4.3.1.4, C.3.3].
    #[must_use]
    pub fn tan_generator_out_of_sync(mut self) -> Self {
        self.services.generator_out_of_sync = true;
        self
    }

    /// A registered phone must be activated with this code, which the bank
    /// "sends by SMS": the registration is answered with 3939 (default: no
    /// activation needed) [PINTAN C.3.4.2].
    #[must_use]
    pub fn mobile_activation_code(mut self, code: &str) -> Self {
        self.services.activation_code = Some(code.to_owned());
        self
    }

    /// "SMS-Abbuchungskonto erforderlich" and "Zustimmung zur
    /// Kontaktaufnahme unterstützt" in HIMTRS and HIMTAS (default: both no)
    /// [PINTAN C.3.4.1].
    #[must_use]
    pub fn mobile_parameters(mut self, sms_account_required: bool, contact_consent_supported: bool) -> Self {
        self.services.sms_account_required = sms_account_required;
        self.services.contact_consent_supported = contact_consent_supported;
        self
    }

    /// A warning every login is answered with, for the whole message, such
    /// as 3932 "Bitte führen Sie zunächst eine PIN-Änderung durch" or 3938
    /// "Ihr Zugang ist vorläufig gesperrt" (Codes B.3); may be given more
    /// than once. The dialog opens all the same.
    #[must_use]
    pub fn login_warning(mut self, code: ReturnCode, text: &str) -> Self {
        self.services.login_warnings.push((code, text.to_owned()));
        self
    }

    /// The bank authenticates the initialisation of a dialog of its own for
    /// a PIN/TAN management transaction like any login (the scenario's
    /// [`Scenario::login_sca`]) instead of admitting it without strong
    /// customer authentication [PINTAN B.4.3.1] (default: it admits it).
    #[must_use]
    pub fn management_dialogs_authenticated(mut self) -> Self {
        self.services.management_sca = true;
        self
    }

    /// "Eingabe von ATC und TAN erforderlich" in HITAUS (default: no)
    /// [PINTAN C.3.2].
    #[must_use]
    pub fn tan_generator_confirmation_required(mut self, required: bool) -> Self {
        self.services.generator_confirmation_required = required;
        self
    }
}

/// What the bank recorded about the account services: part of the
/// [`Ledger`](super::Ledger) ([`Ledger::services`](super::Ledger::services)).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServicesLog {
    pub(crate) statements_delivered: Vec<u32>,
    pub(crate) acknowledged: Vec<Option<Vec<u8>>>,
    pub(crate) refused_acknowledgements: u32,
    pub(crate) pin_changes: u32,
    pub(crate) pin_locks: u32,
    pub(crate) pin_unlocks: u32,
    pub(crate) mobiles_registered: Vec<(TanMediumName, String)>,
    pub(crate) mobiles_activated: Vec<TanMediumName>,
    pub(crate) media_removed: Vec<(Option<TanMediumName>, bool)>,
    pub(crate) generators_activated: Vec<String>,
    pub(crate) generator_syncs: Vec<u32>,
}

impl ServicesLog {
    /// The numbers of the electronic statements delivered, in order.
    pub fn statements_delivered(&self) -> &[u32] {
        &self.statements_delivered
    }

    /// The acknowledgements accepted, each with the receipt code it
    /// carried, in order.
    pub fn acknowledged(&self) -> &[Option<Vec<u8>>] {
        &self.acknowledged
    }

    /// How many acknowledgements the bank refused because they did not
    /// follow the answer that delivered the statement.
    pub fn refused_acknowledgements(&self) -> u32 {
        self.refused_acknowledgements
    }

    /// How many PIN changes the bank executed.
    pub fn pin_changes(&self) -> u32 {
        self.pin_changes
    }

    /// How many times the user locked the access.
    pub fn pin_locks(&self) -> u32 {
        self.pin_locks
    }

    /// How many times a PIN lock was lifted.
    pub fn pin_unlocks(&self) -> u32 {
        self.pin_unlocks
    }

    /// The phones registered: medium name and number as received.
    pub fn mobiles_registered(&self) -> &[(TanMediumName, String)] {
        &self.mobiles_registered
    }

    /// The phones activated.
    pub fn mobiles_activated(&self) -> &[TanMediumName] {
        &self.mobiles_activated
    }

    /// The media removed: the name (none for a generator) and whether they
    /// were deleted (`true`) or deactivated.
    pub fn media_removed(&self) -> &[(Option<TanMediumName>, bool)] {
        &self.media_removed
    }

    /// The card numbers activated as TAN generators.
    pub fn generators_activated(&self) -> &[String] {
        &self.generators_activated
    }

    /// The counters (ATC) of the synchronisations the bank accepted.
    pub fn generator_syncs(&self) -> &[u32] {
        &self.generator_syncs
    }
}

/// One electronic statement as the bank holds it now.
#[derive(Debug, Clone)]
pub(crate) struct HeldStatement {
    pub(crate) statement: MockElectronicStatement,
    /// Delivered at least once.
    pub(crate) fetched: bool,
    /// Its receipt arrived (or, fetched in the scenario, is taken as
    /// arrived).
    pub(crate) acknowledged: bool,
}

/// The statements the bank delivered in one answer and expects to be
/// acknowledged in the very next message of that dialog [Messages C.9.4].
#[derive(Debug, Clone)]
pub(crate) struct Delivery {
    pub(crate) dialog: String,
    pub(crate) message: u16,
    /// Number and receipt code of each statement still to acknowledge.
    pub(crate) receipts: Vec<(u32, Option<Vec<u8>>)>,
}

/// What the account services hold now: the scenario's, as changed by the
/// transactions executed since (a new PIN, a lock, statements fetched,
/// media registered or removed).
#[derive(Clone)]
pub(crate) struct ServicesState {
    /// The PIN the bank accepts.
    pub(crate) pin: String,
    pub(crate) pin_locked: bool,
    pub(crate) pin_change_required: bool,
    pub(crate) generator_out_of_sync: bool,
    pub(crate) statements: Vec<HeldStatement>,
    /// The user's TAN media, as `HKTAB` lists them.
    pub(crate) media: Vec<MockTanMedium>,
    /// Phones registered and waiting for their activation code.
    pub(crate) unactivated: Vec<TanMediumName>,
    /// The customer message being answered: dialog and message number.
    pub(crate) current: Option<(String, u16)>,
    /// The statements of the last answer that delivered any, while they
    /// wait for their acknowledgement.
    pub(crate) delivered: Option<Delivery>,
}

impl ServicesState {
    /// The state a bank of `scenario` starts with.
    pub(crate) fn of(scenario: &Scenario) -> Self {
        let services = &scenario.services;
        let statements = services
            .statements
            .iter()
            .map(|statement| HeldStatement {
                statement: statement.clone(),
                fetched: statement.fetched,
                acknowledged: statement.fetched,
            })
            .collect();
        Self {
            pin: scenario.pin.clone(),
            pin_locked: services.pin_locked,
            pin_change_required: services.pin_change_required,
            generator_out_of_sync: services.generator_out_of_sync,
            statements,
            media: scenario.tan_media.clone(),
            unactivated: Vec::new(),
            current: None,
            delivered: None,
        }
    }
}

/// The PIN is not printed, like every PIN.
impl std::fmt::Debug for ServicesState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServicesState")
            .field("pin_locked", &self.pin_locked)
            .field("pin_change_required", &self.pin_change_required)
            .field("statements", &self.statements.len())
            .finish_non_exhaustive()
    }
}
