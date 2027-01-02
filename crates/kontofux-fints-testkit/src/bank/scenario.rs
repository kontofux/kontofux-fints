//! What the mock bank is like and how it behaves: a builder.
//!
//! [`Scenario::new`] is a bank that works: it knows the test user of
//! [`crate::fixtures`], holds one account, offers one two-step TAN method,
//! demands strong customer authentication for orders but not for reading
//! or for the login, and offers no Verification of Payee. Each builder
//! method changes one aspect.

use std::collections::HashMap;

use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::types::{BankCode, SepaDescriptor, UserId};

use super::account::{MockAccount, MockBalance, MockPendingItems, MockStatement};
use super::debit::MockDebits;
use super::exemption::MockExemptionOrder;
use super::fault::{At, Fault};
use super::instant::InstantOutcome;
use super::internal::MockRecipientAccount;
use super::payee::PayeeOutcome;
use super::rah::RahBank;
use super::reshape::Reshape;
use super::returned::MockReturns;
use super::securities::MockSecurities;
use super::services::MockServices;
use super::standing::MockStandingOrder;
use super::tan::{MockTanMedium, MockTanMethod};
use super::transaction::{Sca, Transaction};
use super::trusted::MockTrust;
use crate::fixtures;

/// A rejection the bank gives instead of executing a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub(crate) code: ReturnCode,
    pub(crate) text: String,
}

/// The mock bank's behaviour. See the module documentation for the
/// defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scenario {
    pub(crate) bank: BankCode,
    pub(crate) bank_name: String,
    pub(crate) user: UserId,
    pub(crate) pin: String,
    pub(crate) tan: String,
    pub(crate) anonymous_dialogs: bool,
    pub(crate) accounts: Vec<MockAccount>,
    pub(crate) tan_methods: Vec<MockTanMethod>,
    pub(crate) tan_media: Vec<MockTanMedium>,
    pub(crate) login_sca: Sca,
    pub(crate) sca: HashMap<Transaction, Sca>,
    pub(crate) page_sca: Vec<(Transaction, u32)>,
    pub(crate) offered: Vec<Transaction>,
    pub(crate) sepa_descriptors: Vec<SepaDescriptor>,
    pub(crate) camt_schemas: Vec<SepaDescriptor>,
    pub(crate) balances: Vec<MockBalance>,
    pub(crate) statements: Vec<MockStatement>,
    pub(crate) pending_items: Vec<MockPendingItems>,
    pub(crate) recipients: Vec<MockRecipientAccount>,
    pub(crate) internal_payee_checked: bool,
    pub(crate) per_page: Vec<(Transaction, usize)>,
    pub(crate) standing_orders: Vec<MockStandingOrder>,
    pub(crate) standing_orders_per_page: Option<usize>,
    pub(crate) dated_standing_order_changes: u8,
    pub(crate) standing_order_days: Option<Vec<u8>>,
    pub(crate) dated_standing_order_deletion: bool,
    pub(crate) order_data_required: bool,
    pub(crate) instant_conversion: bool,
    pub(crate) instant_outcome: InstantOutcome,
    pub(crate) payee: Option<PayeeOutcome>,
    pub(crate) payee_interim: Option<PayeeOutcome>,
    pub(crate) payee_notice: Option<String>,
    pub(crate) payee_notice_structured: bool,
    pub(crate) payee_report_only: bool,
    pub(crate) payee_results: Vec<(String, PayeeOutcome)>,
    pub(crate) payee_report_stepwise: bool,
    pub(crate) payee_result_omitted: bool,
    pub(crate) payee_opt_out_notice: Option<String>,
    pub(crate) refusals: Vec<(Transaction, Refusal)>,
    pub(crate) faults: Vec<(At, Fault)>,
    pub(crate) reshapes: Vec<(At, Vec<Reshape>)>,
    pub(crate) continue_across_dialogs: bool,
    pub(crate) warnings: Vec<Refusal>,
    pub(crate) debits: MockDebits,
    pub(crate) returns: MockReturns,
    pub(crate) trust: MockTrust,
    pub(crate) exemptions: Vec<MockExemptionOrder>,
    pub(crate) institutions: Vec<(u8, String)>,
    pub(crate) user_permissions_apart: bool,
    pub(crate) securities: MockSecurities,
    pub(crate) services: MockServices,
    pub(crate) rah: Option<RahBank>,
    pub(crate) strong_authentication: bool,
    pub(crate) announce_methods: bool,
    pub(crate) bank_messages: Vec<(String, String)>,
    pub(crate) hipins_exempt: Vec<Transaction>,
    pub(crate) upd_lists_all: bool,
    pub(crate) versions: Vec<(Transaction, Vec<u16>)>,
    pub(crate) national_accounts: bool,
    pub(crate) transaction_formats: Vec<(Transaction, Vec<SepaDescriptor>)>,
    pub(crate) max_message_kib: Option<u16>,
    pub(crate) standing_order_schedule_fixed: bool,
    pub(crate) pin_length: (Option<u8>, Option<u8>),
    pub(crate) single_bookings: bool,
    pub(crate) max_checked_transactions: u32,
}

impl Default for Scenario {
    fn default() -> Self {
        Self::new()
    }
}

impl Scenario {
    /// A bank that works, with the defaults described in the module
    /// documentation.
    pub fn new() -> Self {
        Self {
            bank: fixtures::bank_code(),
            bank_name: fixtures::BANK_NAME.to_owned(),
            user: fixtures::user(),
            pin: fixtures::PIN.to_owned(),
            tan: fixtures::TAN.to_owned(),
            anonymous_dialogs: true,
            accounts: vec![MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER)],
            tan_methods: vec![MockTanMethod::two_step(fixtures::tan_method(), "TAN per SMS")],
            tan_media: Vec::new(),
            login_sca: Sca::NotRequired,
            sca: HashMap::new(),
            page_sca: Vec::new(),
            offered: Transaction::ALL.to_vec(),
            sepa_descriptors: vec![fixtures::pain_001(), fixtures::camt_052()],
            camt_schemas: vec![fixtures::camt_052()],
            balances: Vec::new(),
            statements: Vec::new(),
            pending_items: Vec::new(),
            recipients: Vec::new(),
            internal_payee_checked: false,
            per_page: Vec::new(),
            standing_orders: Vec::new(),
            standing_orders_per_page: None,
            dated_standing_order_changes: 0,
            standing_order_days: None,
            dated_standing_order_deletion: false,
            order_data_required: false,
            instant_conversion: false,
            instant_outcome: InstantOutcome::Executed,
            payee: None,
            payee_interim: None,
            payee_notice: None,
            payee_notice_structured: false,
            payee_report_only: false,
            payee_results: Vec::new(),
            payee_report_stepwise: false,
            payee_result_omitted: false,
            payee_opt_out_notice: None,
            refusals: Vec::new(),
            faults: Vec::new(),
            reshapes: Vec::new(),
            continue_across_dialogs: false,
            warnings: Vec::new(),
            debits: MockDebits::default(),
            returns: MockReturns::default(),
            trust: MockTrust::default(),
            exemptions: Vec::new(),
            institutions: Vec::new(),
            user_permissions_apart: false,
            securities: MockSecurities::default(),
            services: MockServices::default(),
            rah: None,
            strong_authentication: true,
            announce_methods: true,
            bank_messages: Vec::new(),
            hipins_exempt: Vec::new(),
            upd_lists_all: true,
            versions: Vec::new(),
            national_accounts: true,
            transaction_formats: Vec::new(),
            max_message_kib: None,
            standing_order_schedule_fixed: false,
            pin_length: (Some(5), Some(20)),
            single_bookings: true,
            max_checked_transactions: 1000,
        }
    }

    /// The bank's code (default: [`fixtures::BANK_CODE`]).
    #[must_use]
    pub fn bank(mut self, bank: BankCode) -> Self {
        self.bank = bank;
        self
    }

    /// The user the bank knows (default: [`fixtures::USER`]).
    #[must_use]
    pub fn user(mut self, user: UserId) -> Self {
        self.user = user;
        self
    }

    /// The PIN the bank accepts; anything else is refused with return code
    /// 9942, "PIN falsch" (default: [`fixtures::PIN`]).
    #[must_use]
    pub fn pin(mut self, pin: &str) -> Self {
        self.pin = pin.to_owned();
        self
    }

    /// The TAN the bank accepts; anything else is refused with return code
    /// 9941 (default: [`fixtures::TAN`]).
    #[must_use]
    pub fn tan(mut self, tan: &str) -> Self {
        self.tan = tan.to_owned();
        self
    }

    /// Whether the bank answers an anonymous dialog with its parameter data
    /// (default) or refuses it [Formals C.5].
    #[must_use]
    pub fn anonymous_dialogs(mut self, allowed: bool) -> Self {
        self.anonymous_dialogs = allowed;
        self
    }

    /// Replaces the accounts (default: one account,
    /// [`fixtures::IBAN`]).
    #[must_use]
    pub fn accounts(mut self, accounts: Vec<MockAccount>) -> Self {
        self.accounts = accounts;
        self
    }

    /// Replaces the TAN methods allowed for the user (default: one two-step
    /// method, [`fixtures::TAN_METHOD`]).
    #[must_use]
    pub fn tan_methods(mut self, methods: Vec<MockTanMethod>) -> Self {
        self.tan_methods = methods;
        self
    }

    /// Replaces the TAN methods with this one.
    #[must_use]
    pub fn tan_method(self, method: MockTanMethod) -> Self {
        self.tan_methods(vec![method])
    }

    /// The user's TAN media, listed by `HKTAB` (default: none).
    #[must_use]
    pub fn tan_media(mut self, media: Vec<MockTanMedium>) -> Self {
        self.tan_media = media;
        self
    }

    /// Whether opening an authenticated dialog needs strong customer
    /// authentication (default: [`Sca::NotRequired`]) [PINTAN B.4.3].
    ///
    /// With [`Sca::Required`] the bank refuses a one-step synchronisation
    /// (function 999) with 9075 and the methods allowed for the user, as a
    /// bank does that no longer accepts a login without strong
    /// authentication [PINTAN B.4.3.1, Codes B.4]; the synchronisation with
    /// a TAN method then needs a TAN, with a decoupled method it is exempt
    /// (3076), so that a test of the login's approval counts only the
    /// login's status requests.
    #[must_use]
    pub fn login_sca(mut self, sca: Sca) -> Self {
        self.login_sca = sca;
        self
    }

    /// Whether `transaction` needs strong customer authentication (default:
    /// [`Transaction::default_sca`]).
    #[must_use]
    pub fn sca(mut self, transaction: Transaction, sca: Sca) -> Self {
        self.sca.insert(transaction, sca);
        self
    }

    /// `transaction` needs strong customer authentication for page `page`
    /// only (1 is the first request, 2 the first one with a touchdown
    /// point), as banks do for transactions older than 90 days; the other
    /// pages follow [`Scenario::sca`]. May be given for several pages.
    #[must_use]
    pub fn sca_on_page(mut self, transaction: Transaction, page: u32) -> Self {
        self.page_sca.push((transaction, page));
        self
    }

    /// The bank's parameter data do not offer `transaction` (default: every
    /// transaction is offered).
    #[must_use]
    pub fn not_offered(mut self, transaction: Transaction) -> Self {
        self.offered.retain(|offered| *offered != transaction);
        self
    }

    /// Replaces the SEPA schemas the bank accepts (`HISPAS`; default:
    /// pain.001.001.09 and camt.052.001.08).
    #[must_use]
    pub fn sepa_descriptors(mut self, descriptors: Vec<SepaDescriptor>) -> Self {
        self.sepa_descriptors = descriptors;
        self
    }

    /// The camt.052 versions the bank lists for `HKCAZ` ("Unterstützte
    /// camt-messages" in `HICAZS`; default: camt.052.001.08)
    /// [Messages C.2.3.1.1.1].
    #[must_use]
    pub fn camt_schemas(mut self, schemas: Vec<SepaDescriptor>) -> Self {
        self.camt_schemas = schemas;
        self
    }

    /// The balance of an account (default: none; the bank answers 3010, "no
    /// entries").
    #[must_use]
    pub fn balance(mut self, balance: MockBalance) -> Self {
        self.balances.push(balance);
        self
    }

    /// The transactions of an account (default: none; 3010).
    #[must_use]
    pub fn statement(mut self, statement: MockStatement) -> Self {
        self.statements.push(statement);
        self
    }

    /// The transactions of an account not booked yet that `HKVMK` lists
    /// (default: none; 3010) [Messages C.2.1.1.5]. Those that come with a
    /// statement are [`MockStatement::pending`].
    #[must_use]
    pub fn pending_items(mut self, items: MockPendingItems) -> Self {
        self.pending_items.push(items);
        self
    }

    /// A standing order the bank holds before the test starts.
    #[must_use]
    pub fn standing_order(mut self, order: MockStandingOrder) -> Self {
        self.standing_orders.push(order);
        self
    }

    /// The bank lists at most `orders` standing orders per answer and
    /// continues with a touchdown point (default: all at once)
    /// [Messages C.10.2.3.4, Formals B.6.3].
    #[must_use]
    pub fn standing_orders_per_page(mut self, orders: usize) -> Self {
        self.standing_orders_per_page = Some(orders);
        self
    }

    /// How many dated changes of a standing order the bank accepts
    /// ("Anzahl terminierte Änderungen" in `HICDNS`; default 0: a change
    /// takes effect with the next execution only) [Messages C.10.2.3.2].
    #[must_use]
    pub fn dated_standing_order_changes(mut self, changes: u8) -> Self {
        self.dated_standing_order_changes = changes;
        self
    }

    /// The days of the month the bank allows for standing orders
    /// ("Ausführungstage pro Monat" in `HICDES` and `HICDNS`, `01`–`30`,
    /// `97`–`99` for the last days; default: all) [Messages C.10.2.3.1,
    /// C.10.2.3.2]. It refuses an order on another day.
    #[must_use]
    pub fn standing_order_days(mut self, days: &[u8]) -> Self {
        self.standing_order_days = Some(days.to_vec());
        self
    }

    /// Whether the bank accepts a deletion of a standing order from a date
    /// ("Löschung terminierbar" in `HICDLS`; default: no)
    /// [Messages C.10.2.3.6].
    #[must_use]
    pub fn dated_standing_order_deletion(mut self, allowed: bool) -> Self {
        self.dated_standing_order_deletion = allowed;
        self
    }

    /// Whether the bank asks for the order's data (schema and document) with
    /// the deletion of a scheduled transfer or a standing order ("Senden der
    /// Auftragsdaten erforderlich" in `HICSLS` and `HICDLS`; default: no)
    /// [Messages C.10.2.2.4, C.10.2.3.6]. It then refuses a deletion
    /// without them.
    #[must_use]
    pub fn order_data_required(mut self, required: bool) -> Self {
        self.order_data_required = required;
        self
    }

    /// Whether the bank allows instant payments to be converted to standard
    /// credit transfers ("Umwandlung nach SEPA-Überweisung zulässig erlaubt"
    /// in `HIIPZS`; default: no) [Messages C.10.2.9.1.2].
    #[must_use]
    pub fn instant_conversion(mut self, allowed: bool) -> Self {
        self.instant_conversion = allowed;
        self
    }

    /// What becomes of every instant payment (default:
    /// [`InstantOutcome::Executed`]).
    #[must_use]
    pub fn instant_outcome(mut self, outcome: InstantOutcome) -> Self {
        self.instant_outcome = outcome;
        self
    }

    /// The bank requires Verification of Payee for credit transfers
    /// (`HIVPPS`) and every check has this outcome (default: the bank
    /// offers no check) [VOP C.10.7].
    #[must_use]
    pub fn payee_check(mut self, outcome: PayeeOutcome) -> Self {
        self.payee = Some(outcome);
        self
    }

    /// The answers that say the check is still going on
    /// ([`PayeeOutcome::Pending`]) carry `outcome` already, as a single
    /// result or in the report a batch gets (default: they carry none). Its
    /// return codes are not sent: 3093 says that the result is not final
    /// [VOP C.10.7.1.1]. [`PayeeOutcome::Pending`] itself is the result
    /// `PDNG`.
    #[must_use]
    pub fn payee_interim(mut self, outcome: PayeeOutcome) -> Self {
        self.payee_interim = Some(outcome);
        self
    }

    /// The bank's notice about authorising despite a deviation
    /// ("Aufklärungstext"), sent with every result that needs confirmation
    /// [VOP C.10.7.1.1].
    #[must_use]
    pub fn payee_notice(mut self, notice: &str) -> Self {
        self.payee_notice = Some(notice.to_owned());
        self
    }

    /// Whether the bank's notices may carry formatting marks
    /// ("Aufklärungstext strukturiert" in `HIVPPS` and `HIVOOS`; default:
    /// no) [VOP D].
    #[must_use]
    pub fn payee_notice_structured(mut self, structured: bool) -> Self {
        self.payee_notice_structured = structured;
        self
    }

    /// Whether the bank reports the result of a single transfer's
    /// Verification of Payee only in a payment status report (pain.002),
    /// as for a batch, without a single result (default: no). Atruvia and
    /// Commerzbank answer so (behaviour reported by python-fints #220,
    /// #223).
    #[must_use]
    pub fn payee_report_only(mut self, report_only: bool) -> Self {
        self.payee_report_only = report_only;
        self
    }

    /// In the report on a batch, the payments with the end-to-end reference
    /// `end_to_end` have this result instead of the one of
    /// [`Self::payee_check`] and [`Self::payee_interim`], which the others
    /// have and which alone decides the return codes. One that is
    /// [`PayeeOutcome::Pending`] is `PDNG` while the check goes on and has
    /// its result in the last report.
    #[must_use]
    pub fn payee_result_for(mut self, end_to_end: &str, outcome: PayeeOutcome) -> Self {
        self.payee_results.push((end_to_end.to_owned(), outcome));
        self
    }

    /// Whether the report on a batch comes in steps ("schrittweise
    /// Lieferung", default: no) [VOP D]: the payments that match are only
    /// counted, never listed, and a report after one of
    /// [`Self::payee_interim`] lists only payments that were pending in it.
    #[must_use]
    pub fn payee_report_stepwise(mut self, stepwise: bool) -> Self {
        self.payee_report_stepwise = stepwise;
        self
    }

    /// The bank's notice about authorising a batch without a Verification
    /// of Payee ("Aufklärungstext Opt-Out", `HIVOO`), sent when an order
    /// waives the check [VOP C.10.7.2]. A batch that waives the check is
    /// answered with this notice and code 3090 in a `HIVOO`, and the bank
    /// expects the confirmation (`HKVPA`) with the authorisation; the
    /// order is not submitted again [VOP C.10.7.1 "Opt-Out", E.8.1.1.3].
    #[must_use]
    pub fn payee_opt_out_notice(mut self, notice: &str) -> Self {
        self.payee_opt_out_notice = Some(notice.to_owned());
        self
    }

    /// The bank declines `transaction` with `code` (a 9xxx code) and `text`
    /// instead of executing it. The dialog stays open [Formals B.7.5].
    #[must_use]
    pub fn reject(mut self, transaction: Transaction, code: ReturnCode, text: &str) -> Self {
        self.refusals.push((transaction, Refusal { code, text: text.to_owned() }));
        self
    }

    /// The bank adds a warning (a 3xxx code) with `text` to every answer
    /// that executes an order or returns data.
    #[must_use]
    pub fn warning(mut self, code: ReturnCode, text: &str) -> Self {
        self.warnings.push(Refusal { code, text: text.to_owned() });
        self
    }

    /// `fault` happens at `at`, once.
    #[must_use]
    pub fn fault(mut self, at: At, fault: Fault) -> Self {
        self.faults.push((at, fault));
        self
    }

    /// The bank's answer at `at` is changed by `edits`, in their order,
    /// once: return codes on other segments, another message code, data
    /// segments left out ([`Reshape`]). The bank processes the message as
    /// it would without them.
    #[must_use]
    pub fn reshape(mut self, at: At, edits: impl IntoIterator<Item = Reshape>) -> Self {
        self.reshapes.push((at, edits.into_iter().collect()));
        self
    }

    /// Whether a challenge may be answered in a new dialog after its own
    /// dialog ended or timed out ("Auftrag dialogübergreifend erlaubt" in
    /// `HITANS`; default: no) [PINTAN B.5.2].
    #[must_use]
    pub fn continue_across_dialogs(mut self, allowed: bool) -> Self {
        self.continue_across_dialogs = allowed;
        self
    }

    /// Whether the bank demands strong customer authentication for
    /// `transaction`.
    pub(crate) fn sca_of(&self, transaction: Transaction) -> Sca {
        self.sca.get(&transaction).copied().unwrap_or(transaction.default_sca())
    }

    /// Whether the bank demands strong customer authentication for page
    /// `page` of `transaction` ([`Scenario::sca_on_page`]). A page that
    /// needs none, of a transaction that needs it on another page, is
    /// exempted (3076): `HIPINS` asks for `HKTAN` with every page then
    /// [PINTAN B.4.2.1.1 Schritt 1a, 2b (A)].
    pub(crate) fn sca_of_page(&self, transaction: Transaction, page: u32) -> Sca {
        let listed = |this_page: bool| {
            self.page_sca.iter().any(|(paged, at)| *paged == transaction && (*at == page) == this_page)
        };
        match (listed(true), listed(false), self.sca_of(transaction)) {
            (true, _, _) => Sca::Required,
            (false, true, Sca::NotRequired) => Sca::Exempt,
            (_, _, sca) => sca,
        }
    }

    /// Whether `HIPINS` asks for a TAN with `transaction`: it needs strong
    /// customer authentication or an exemption on some page.
    pub(crate) fn tan_required(&self, transaction: Transaction) -> bool {
        if self.hipins_exempt.contains(&transaction) {
            return false;
        }
        self.sca_of(transaction) != Sca::NotRequired || self.page_sca.iter().any(|(paged, _)| *paged == transaction)
    }

    /// The bank's refusal of `transaction`, if the scenario has one.
    pub(crate) fn refusal_of(&self, transaction: Transaction) -> Option<&Refusal> {
        self.refusals.iter().find(|(refused, _)| *refused == transaction).map(|(_, refusal)| refusal)
    }

    /// The TAN method with `id`.
    pub(crate) fn method(&self, id: kontofux_fints::types::TanMethodId) -> Option<&MockTanMethod> {
        self.tan_methods.iter().find(|method| method.id == id)
    }

    /// The bank's code.
    pub fn bank_code(&self) -> &BankCode {
        &self.bank
    }

    /// The user the bank knows.
    pub fn user_id(&self) -> &UserId {
        &self.user
    }
}
