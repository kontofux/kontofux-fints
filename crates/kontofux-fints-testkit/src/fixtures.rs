//! Synthetic test data: a bank that does not exist, a user without a real
//! login, accounts whose IBANs are either the well-known test IBAN or were
//! computed for the bank code `00000000`, and payment documents that name no
//! real person.
//!
//! The defaults of [`crate::bank::Scenario::new`] are made of these values,
//! so an access built with [`setup`] and [`credentials`] fits a default mock
//! bank.

use kontofux_fints::payload::{DebitScheme, SepaDocument};
use kontofux_fints::sca::Credentials;
use kontofux_fints::setup::{Product, Setup};
use kontofux_fints::types::{
    AccountRef, Amount, BankCode, Currency, Date, Decimal, Iban, InvalidValue, OrderRef, Pin, ProductId,
    SepaDescriptor, Tan, TanMediumName, TanMethodId, Time, Timestamp, UserId,
};

/// The Bankleitzahl of the mock bank. No bank has it.
pub const BANK_CODE: &str = "00000000";
/// The name the mock bank gives itself in its parameter data.
pub const BANK_NAME: &str = "Testkit Bank";
/// The login of the test user.
pub const USER: &str = "test-user";
/// The PIN the mock bank accepts by default.
pub const PIN: &str = "11111";
/// The TAN the mock bank accepts by default.
pub const TAN: &str = "123456";
/// The registration id of the test application. Not a registered one.
pub const PRODUCT: &str = "TESTKIT-UNREGISTERED";
/// The user's first account: the well-known test IBAN.
pub const IBAN: &str = "DE89370400440532013000";
/// The user's second account, computed for the bank code `00000000`.
pub const SECOND_IBAN: &str = "DE79000000001234567890";
/// The payee of the test transfers, computed for the bank code `00000000`.
pub const PAYEE_IBAN: &str = "DE84000000009876543210";
/// The holder of the user's accounts.
pub const HOLDER: &str = "Erika Mustermann";
/// The payee's name as the application writes it into a transfer.
pub const PAYEE: &str = "Max Mustermann";
/// The schema of the test transfers.
pub const PAIN_001: &str = "urn:iso:std:iso:20022:tech:xsd:pain.001.001.09";
/// The schema of the test statements in camt format.
pub const CAMT_052: &str = "urn:iso:std:iso:20022:tech:xsd:camt.052.001.08";
/// The older camt.052 version German banks used until 2025.
pub const CAMT_052_V2: &str = "urn:iso:std:iso:20022:tech:xsd:camt.052.001.02";
/// The two-step TAN method of the default scenario.
pub const TAN_METHOD: u16 = 942;
/// The decoupled TAN method used by the scenarios that need one.
pub const DECOUPLED_METHOD: u16 = 946;
/// The TAN medium used by the scenarios that need one.
pub const TAN_MEDIUM: &str = "Test phone";

/// Turns the validation result of a constant into its value.
///
/// Every constant of this module is valid (`tests::every_fixture_is_valid`
/// checks each one), so the error case cannot occur for them; this function
/// is only ever called with those constants.
#[allow(clippy::expect_used, reason = "only called with the constants of this module, which are checked by its tests")]
fn valid<T>(value: Result<T, InvalidValue>) -> T {
    value.expect("fixtures are valid")
}

/// The time of every fixture: 2026-01-02 10:00:00.
pub fn now() -> Timestamp {
    Timestamp::new(valid(Date::new(2026, 1, 2)), valid(Time::new(10, 0, 0)))
}

/// The mock bank's code.
pub fn bank_code() -> BankCode {
    valid(BankCode::germany(BANK_CODE))
}

/// The test user's login.
pub fn user() -> UserId {
    valid(UserId::new(USER))
}

/// The test application's product registration.
pub fn product() -> Product {
    valid(Product::new(valid(ProductId::new(PRODUCT)), "1.0"))
}

/// The setup of an access for `user` at the bank `bank`, with the test
/// product and every other choice at its default.
pub fn setup_for(bank: BankCode, user: UserId) -> Setup {
    #[allow(clippy::expect_used, reason = "the product, the only mandatory part, is set")]
    Setup::builder(bank, user).product(product()).build().expect("a setup with a product is complete")
}

/// The setup of the test user at the mock bank.
pub fn setup() -> Setup {
    setup_for(bank_code(), user())
}

/// The test user's PIN as credentials.
pub fn credentials() -> Credentials {
    Credentials::from(Pin::new(PIN.to_owned()))
}

/// Credentials with a PIN the mock bank does not accept.
pub fn wrong_credentials() -> Credentials {
    Credentials::from(Pin::new("99999".to_owned()))
}

/// The TAN the mock bank accepts.
pub fn tan() -> Tan {
    Tan::new(TAN.to_owned())
}

/// A TAN the mock bank does not accept.
pub fn wrong_tan() -> Tan {
    Tan::new("000000".to_owned())
}

/// The two-step TAN method of the default scenario.
pub fn tan_method() -> TanMethodId {
    valid(TanMethodId::new(TAN_METHOD))
}

/// The decoupled TAN method.
pub fn decoupled_method() -> TanMethodId {
    valid(TanMethodId::new(DECOUPLED_METHOD))
}

/// The TAN medium of the scenarios that need one.
pub fn tan_medium() -> TanMediumName {
    valid(TanMediumName::new(TAN_MEDIUM))
}

/// An IBAN from one of the constants of this module.
pub fn iban(constant: &str) -> Iban {
    valid(Iban::parse(constant))
}

/// The user's first account as the application keeps it.
pub fn account() -> AccountRef {
    AccountRef::sepa(iban(IBAN), None)
}

/// An amount in euros, given in cents, in its shortest form: `euros(100_000)`
/// is 1000 with no decimal places. That is how every amount read from a bank
/// looks (`wrt` carries no trailing zeros, Formals B.4.1), and [`Decimal`]
/// compares structurally, so a fixture compares equal to what the client
/// read.
pub fn euros(cents: i64) -> Amount {
    let (mut mantissa, mut scale) = (cents, 2);
    while scale > 0 && mantissa % 10 == 0 {
        mantissa /= 10;
        scale -= 1;
    }
    Amount { value: valid(Decimal::new(mantissa, scale)), currency: Currency::EUR }
}

/// A date of the fixtures' year.
pub fn date(month: u8, day: u8) -> Date {
    valid(Date::new(2026, month, day))
}

/// The application's reference of its `n`-th test order: `order-<n>`.
pub fn order_ref(n: u32) -> OrderRef {
    valid(OrderRef::new(&format!("order-{n}")))
}

/// The SEPA descriptor of the test transfers.
pub fn pain_001() -> SepaDescriptor {
    valid(SepaDescriptor::new(PAIN_001))
}

/// The SEPA descriptor of the test statements in camt format.
pub fn camt_052() -> SepaDescriptor {
    valid(SepaDescriptor::new(CAMT_052))
}

/// The SEPA descriptor of the older camt.052 version ([`CAMT_052_V2`]).
pub fn camt_052_v2() -> SepaDescriptor {
    valid(SepaDescriptor::new(CAMT_052_V2))
}

/// `n` small synthetic camt.052 documents, distinct from each other: the
/// core treats them as opaque bytes, so they only need to be told apart.
pub fn camt_documents(first: u32, n: u32) -> Vec<Vec<u8>> {
    (first..first + n)
        .map(|id| {
            format!("<Document><BkToCstmrAcctRpt><Id>TESTKIT-{id}</Id></BkToCstmrAcctRpt></Document>").into_bytes()
        })
        .collect()
}

/// A pain.001 document from the user's first account to the test payee.
///
/// The core does not interpret documents (`../kontofux-fints/docs/ARCHITECTURE.md`
/// §9.3), so this one is a small synthetic stand-in that carries the amount
/// and the end-to-end id where a reader of a recording would look for them.
pub fn transfer_document(cents: i64, end_to_end: &str) -> SepaDocument {
    let xml = format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
            "<Document xmlns=\"{schema}\"><CstmrCdtTrfInitn>",
            "<PmtInf><DbtrAcct><Id><IBAN>{debtor}</IBAN></Id></DbtrAcct>",
            "<CdtTrfTxInf><PmtId><EndToEndId>{end_to_end}</EndToEndId></PmtId>",
            "<Amt><InstdAmt Ccy=\"EUR\">{euros}.{cents:02}</InstdAmt></Amt>",
            "<Cdtr><Nm>{payee}</Nm></Cdtr><CdtrAcct><Id><IBAN>{creditor}</IBAN></Id></CdtrAcct>",
            "</CdtTrfTxInf></PmtInf></CstmrCdtTrfInitn></Document>"
        ),
        schema = PAIN_001,
        debtor = IBAN,
        end_to_end = end_to_end,
        euros = cents / 100,
        cents = cents % 100,
        payee = PAYEE,
        creditor = PAYEE_IBAN,
    );
    SepaDocument::new(pain_001(), xml.into_bytes())
}

/// A complete pain.001.001.09 document as a bank lists an order it holds
/// with (`HICDB`, `HICSB`): from the user's first account to the test payee,
/// with `purpose`, and the execution date `date` (`None`: `1999-01-01`, as
/// soon as possible, as a standing order's document often says).
pub fn listed_transfer_document(cents: i64, end_to_end: &str, purpose: &str, date: Option<Date>) -> SepaDocument {
    let amount = format!("{}.{:02}", cents / 100, cents % 100);
    let date = date.map_or_else(|| "1999-01-01".to_owned(), |date| date.to_string());
    let xml = format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
            "<Document xmlns=\"{schema}\"><CstmrCdtTrfInitn>",
            "<GrpHdr><MsgId>BANK-LISTED-1</MsgId><CreDtTm>2026-01-02T08:00:00.000+01:00</CreDtTm>",
            "<NbOfTxs>1</NbOfTxs><CtrlSum>{amount}</CtrlSum><InitgPty><Nm>{holder}</Nm></InitgPty></GrpHdr>",
            "<PmtInf><PmtInfId>BANK-LISTED-1</PmtInfId><PmtMtd>TRF</PmtMtd><NbOfTxs>1</NbOfTxs>",
            "<CtrlSum>{amount}</CtrlSum><PmtTpInf><SvcLvl><Cd>SEPA</Cd></SvcLvl></PmtTpInf>",
            "<ReqdExctnDt><Dt>{date}</Dt></ReqdExctnDt><Dbtr><Nm>{holder}</Nm></Dbtr>",
            "<DbtrAcct><Id><IBAN>{debtor}</IBAN></Id></DbtrAcct>",
            "<DbtrAgt><FinInstnId><Othr><Id>NOTPROVIDED</Id></Othr></FinInstnId></DbtrAgt><ChrgBr>SLEV</ChrgBr>",
            "<CdtTrfTxInf><PmtId><EndToEndId>{end_to_end}</EndToEndId></PmtId>",
            "<Amt><InstdAmt Ccy=\"EUR\">{amount}</InstdAmt></Amt>",
            "<Cdtr><Nm>{payee}</Nm></Cdtr><CdtrAcct><Id><IBAN>{creditor}</IBAN></Id></CdtrAcct>",
            "<RmtInf><Ustrd>{purpose}</Ustrd></RmtInf></CdtTrfTxInf></PmtInf></CstmrCdtTrfInitn></Document>"
        ),
        schema = PAIN_001,
        holder = HOLDER,
        debtor = IBAN,
        payee = PAYEE,
        creditor = PAYEE_IBAN,
        amount = amount,
        date = date,
        end_to_end = end_to_end,
        purpose = purpose,
    );
    SepaDocument::new(pain_001(), xml.into_bytes())
}

/// The fragments of a synthetic statement, one per page: `pages` pieces
/// whose concatenation is [`statement_document`]. The cuts fall inside
/// records on purpose (Formals B.6.3: a bank may cut anywhere).
pub fn statement_pages(pages: usize) -> Vec<Vec<u8>> {
    let document = statement_document();
    let pages = pages.max(1);
    let cut = |page: usize| page * document.len() / pages;
    (0..pages).map(|page| document.get(cut(page)..cut(page + 1)).unwrap_or_default().to_vec()).collect()
}

/// A synthetic MT940 statement of the user's first account with three
/// bookings.
pub fn statement_document() -> Vec<u8> {
    let mut document = String::new();
    document.push_str(":20:TESTKIT\r\n:25:00000000/0532013000\r\n:28C:1/1\r\n:60F:C260101EUR1000,00\r\n");
    for (day, amount, purpose) in
        [("02", "12,50", "Rechnung 1"), ("03", "7,00", "Rechnung 2"), ("04", "100,00", "Miete")]
    {
        document.push_str(&format!(":61:2601{day}D{amount}NTRFNONREF\r\n:86:116?00SEPA?20{purpose}\r\n"));
    }
    document.push_str(":62F:C260104EUR880,50\r\n-");
    document.into_bytes()
}

/// A synthetic MT942 of the user's first account with two transactions not
/// booked yet, a debit of 35.00 and a credit of 20.00: for
/// [`MockPendingItems`](crate::bank::MockPendingItems).
pub fn pending_items_document() -> Vec<u8> {
    let mut document = String::new();
    document.push_str("\r\n:20:TESTKIT-VMK\r\n:25:00000000/0532013000\r\n:28C:0\r\n");
    document.push_str(":34F:EURD20,00\r\n:13D:2601041000+0100\r\n");
    for (mark, amount, purpose) in [("D", "35,00", "Vormerkung 1"), ("C", "20,00", "Vormerkung 2")] {
        document.push_str(&format!(":61:2601050105{mark}{amount}NTRFNONREF\r\n:86:116?00SEPA?20{purpose}\r\n"));
    }
    document.push_str(":90D:1EUR35,00\r\n:90C:1EUR20,00\r\n-");
    document.into_bytes()
}

/// A complete camt.052.001.08 report of the user's first account with what
/// the format may say and few banks fill: the period, totals, interest
/// conditions and a credit line of the account; a card payment in another
/// currency with its rate, charges, dates, card and references; a transfer
/// with structured remittance information; a returned direct debit with the
/// bank's words and interest compensation; a batch with charges of its own.
/// For [`MockStatement::camt`](crate::bank::MockStatement::camt) with
/// [`camt_052`]; the number in it is a well-known test card number.
pub fn detailed_camt_document() -> Vec<u8> {
    include_bytes!("documents/detailed_camt.xml").to_vec()
}

/// A complete MT940 statement of the user's first account with what German
/// banks put into `:61:` and `:86:` besides the common fields: an IBAN
/// beside an old account number, text behind a purpose code and an IBAN, both
/// reference parties, the amounts of a return and of another currency, a
/// cheque number, an invalid IBAN and an unknown subfield. For
/// [`MockStatement::mt940`](crate::bank::MockStatement::mt940).
pub fn detailed_mt940_document() -> Vec<u8> {
    include_bytes!("documents/detailed_mt940.sta").to_vec()
}

/// The PIN the test user changes to in the tests of a PIN change.
pub const NEW_PIN: &str = "22222";

/// [`NEW_PIN`] as a PIN.
pub fn new_pin() -> Pin {
    Pin::new(NEW_PIN.to_owned())
}

/// [`NEW_PIN`] as credentials.
pub fn new_credentials() -> Credentials {
    Credentials::from(new_pin())
}

/// A synthetic PDF document: a few bytes with the PDF header, nothing a
/// reader could render. Its content is opaque to the library.
pub fn pdf_document(n: u32) -> Vec<u8> {
    format!("%PDF-1.7\n% synthetic statement {n}\n%%EOF\n").into_bytes()
}

/// The schema of the test direct debits.
pub const PAIN_008: &str = "urn:iso:std:iso:20022:tech:xsd:pain.008.001.08";
/// The creditor identifier of the test direct debits: the Deutsche
/// Bundesbank's identifier for tests.
pub const CREDITOR_ID: &str = "DE98ZZZ09999999999";
/// The debtor of the test direct debits, computed for the bank code
/// `00000000`.
pub const DEBTOR_IBAN: &str = PAYEE_IBAN;

/// The SEPA descriptor of the test direct debits.
pub fn pain_008() -> SepaDescriptor {
    valid(SepaDescriptor::new(PAIN_008))
}

/// A synthetic pain.008 document of one SEPA core direct debit of `cents`
/// from [`DEBTOR_IBAN`] to the user's account [`IBAN`], identified by
/// `end_to_end`. Not schema-valid; its content is opaque to the library.
pub fn debit_document(cents: i64, end_to_end: &str) -> SepaDocument {
    debit_document_of("CORE", &[(cents, end_to_end)])
}

/// As [`debit_document`], a SEPA B2B direct debit (local instrument `B2B`).
pub fn b2b_debit_document(cents: i64, end_to_end: &str) -> SepaDocument {
    debit_document_of("B2B", &[(cents, end_to_end)])
}

/// A synthetic pain.008 document of several SEPA core direct debits, one
/// per `(cents, end_to_end)`, carrying the sum of their amounts as its
/// control sum.
pub fn debit_batch_document(debits: &[(i64, &str)]) -> SepaDocument {
    batch_of("CORE", debits)
}

/// As [`debit_batch_document`], SEPA B2B direct debits (local instrument
/// `B2B`): a pain.008 message holds one scheme only (DFÜ agreement,
/// appendix 3, 2.2.2.5 `LclInstrm`: "It is not permissible to mix B2B and
/// core SEPA direct debits in one pain.008 message").
pub fn b2b_debit_batch_document(debits: &[(i64, &str)]) -> SepaDocument {
    batch_of("B2B", debits)
}

fn batch_of(instrument: &str, debits: &[(i64, &str)]) -> SepaDocument {
    let total: i64 = debits.iter().map(|(cents, _)| cents).sum();
    debit_document_of(instrument, debits).with_control_sum(euros(total))
}

fn debit_document_of(instrument: &str, debits: &[(i64, &str)]) -> SepaDocument {
    let transactions: String = debits
        .iter()
        .map(|(cents, end_to_end)| {
            format!(
                concat!(
                    "<DrctDbtTxInf><PmtId><EndToEndId>{end_to_end}</EndToEndId></PmtId>",
                    "<InstdAmt Ccy=\"EUR\">{euros}.{cents:02}</InstdAmt>",
                    "<Dbtr><Nm>{debtor}</Nm></Dbtr><DbtrAcct><Id><IBAN>{iban}</IBAN></Id></DbtrAcct>",
                    "</DrctDbtTxInf>"
                ),
                end_to_end = end_to_end,
                euros = cents / 100,
                cents = cents % 100,
                debtor = PAYEE,
                iban = DEBTOR_IBAN,
            )
        })
        .collect();
    let xml = format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
            "<Document xmlns=\"{schema}\"><CstmrDrctDbtInitn><PmtInf>",
            "<PmtTpInf><LclInstrm><Cd>{instrument}</Cd></LclInstrm><SeqTp>RCUR</SeqTp></PmtTpInf>",
            "<ReqdColltnDt>2026-01-09</ReqdColltnDt>",
            "<CdtrAcct><Id><IBAN>{creditor}</IBAN></Id></CdtrAcct>",
            "<CdtrSchmeId><Id><PrvtId><Othr><Id>{creditor_id}</Id></Othr></PrvtId></Id></CdtrSchmeId>",
            "{transactions}</PmtInf></CstmrDrctDbtInitn></Document>"
        ),
        schema = PAIN_008,
        instrument = instrument,
        creditor = IBAN,
        creditor_id = CREDITOR_ID,
        transactions = transactions,
    );
    // The facts a writer attaches, as `kontofux_fints_formats::bridge` does.
    let scheme = if instrument == "B2B" { DebitScheme::B2b } else { DebitScheme::Core };
    let count = u32::try_from(debits.len()).unwrap_or(u32::MAX);
    SepaDocument::new(pain_008(), xml.into_bytes()).with_transactions(count).with_debit_scheme(scheme)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_fixture_is_valid() {
        let _ = (now(), bank_code(), user(), product(), setup(), credentials(), tan(), wrong_tan());
        let _ = (tan_method(), decoupled_method(), tan_medium(), account(), euros(1250), date(1, 2), order_ref(1));
        let _ = (pain_001(), camt_052(), transfer_document(1250, "E2E-1"));
        let _ = (pain_008(), debit_document(1250, "E2E-1"), debit_batch_document(&[(1, "A"), (2, "B")]));
        for constant in [IBAN, SECOND_IBAN, PAYEE_IBAN] {
            assert_eq!(iban(constant).as_str(), constant);
        }
    }

    #[test]
    fn euros_are_in_their_shortest_form() {
        let decimal = |cents| {
            let value = euros(cents).value;
            (value.mantissa(), value.scale())
        };
        assert_eq!(
            [decimal(123_456), decimal(1250), decimal(100_000), decimal(0)],
            [(123_456, 2), (125, 1), (1000, 0), (0, 0)]
        );
    }

    #[test]
    fn statement_pages_join_to_the_document() {
        for pages in [1, 2, 3, 7] {
            let joined: Vec<u8> = statement_pages(pages).concat();
            assert_eq!(joined, statement_document(), "{pages} pages");
            assert_eq!(statement_pages(pages).len(), pages);
        }
    }
}
