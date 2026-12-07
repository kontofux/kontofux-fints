//! The transaction level: [DK 7.1.7] (TxDtls), [DK 7.1.7.1] (Refs),
//! [DK 7.1.7.2] (AmtDtls), [DK 7.1.7.4] (RltdPties), [DK 7.1.7.6]
//! (RmtInf), [DK 7.1.7.12] (RtrInf), [DK 7.1.8.3] (Chrgs),
//! [DK 7.1.8.5.2] (composite proprietary code).

use kontofux_fints_formats::{Amount, Currency, Decimal, DiagnosticKind};

use super::{STATEMENT, entry, only, read_bytes, single};
use crate::support::{eur, has_at, iban, variant};

#[test]
fn a_single_booking_has_one_transaction_with_the_same_amount() {
    // [DK 7.5]: "For each single entry, there is exactly one set of
    // <TxDtls>. <Ntry><Amt> and <Ntry><NtryDtls><TxDtls><Amt> have the same
    // value."
    let statement = only(STATEMENT);
    for index in 0..3 {
        let booking = entry(&statement, index);
        assert_eq!(booking.transactions().len(), 1);
        assert_eq!(single(booking).amount(), Some(booking.amount()));
    }
}

#[test]
fn the_end_to_end_and_mandate_references_are_read() {
    // [DK 7.1.7.1] Refs/EndToEndId, MndtId.
    let statement = only(STATEMENT);
    assert_eq!(single(entry(&statement, 0)).references().end_to_end_id(), Some("RE-2026-0042"));
    let debit = single(entry(&statement, 1)).references();
    assert_eq!((debit.end_to_end_id(), debit.mandate_id()), (Some("VERS-2026-11"), Some("M-0815")));
}

#[test]
fn the_creditor_identifier_is_the_creditor_s_sepa_identification() {
    // [DK 7.1.7.4] RltdPties/Cdtr/Pty/Id/PrvtId/Othr/Id with SchmeNm/Prtry
    // SEPA: the creditor identifier of a direct debit.
    let statement = only(STATEMENT);
    assert_eq!(single(entry(&statement, 1)).references().creditor_id(), Some("DE98ZZZ09999999999"));
    // Version 02 names the party without Pty: RltdPties/Cdtr/Id/PrvtId.
    let old = only("camt/camt054_v02.xml");
    assert_eq!(entry(&old, 0).transactions()[0].references().creditor_id(), Some("DE98ZZZ09999999999"));
}

#[test]
fn the_creditor_scheme_identification_of_pain_008_is_no_element_of_camt() {
    // pain.008 carries the creditor identifier in CdtrSchmeId; camt has no
    // such element (TransactionParties2 and 6 of camt.052, camt.053 and
    // camt.054, versions 02 and 08: InitgPty, Dbtr, DbtrAcct, UltmtDbtr,
    // Cdtr, CdtrAcct, UltmtCdtr, TradgPty, Prtry), and [DK 7.1.7.4] puts
    // the identifier into Cdtr. An element of that name is unknown: it is
    // reported, not taken for the identifier.
    let document = br#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.053.001.02"><BkToCstmrStmt><Stmt><Id>S</Id>
        <Ntry><Amt Ccy="EUR">5.00</Amt><CdtDbtInd>DBIT</CdtDbtInd><Sts>BOOK</Sts><NtryDtls><TxDtls><RltdPties>
        <Cdtr><Nm>Verein</Nm></Cdtr><CdtrSchmeId><Id><PrvtId><Othr><Id>DE98ZZZ09999999999</Id></Othr></PrvtId></Id>
        </CdtrSchmeId></RltdPties></TxDtls></NtryDtls></Ntry></Stmt></BkToCstmrStmt></Document>"#;
    let read = read_bytes(document).unwrap();
    let field = "Ntry/NtryDtls/TxDtls/RltdPties/CdtrSchmeId";
    assert!(has_at(&read.diagnostics, DiagnosticKind::UnknownField, field), "{:?}", read.diagnostics);
    assert_eq!(single(entry(&read.value[0], 0)).references().creditor_id(), None);
}

#[test]
fn the_entry_s_own_code_has_its_prima_nota() {
    // [DK 7.1.8.5.2] composite code "SWIFT transaction code + GVC + prima
    // nota + text key supplement", here in Ntry/BkTxCd: its prima nota is
    // the entry code's, as its SWIFT code and GVC are.
    let notification = only("camt/camt054_v08.xml");
    let code = entry(&notification, 0).code();
    assert_eq!((code.swift(), code.gvc(), code.prima_nota()), (Some("NDDT"), Some(192), Some("9248")));
    assert_eq!(code.text_key_extension(), None);
}

#[test]
fn the_counterparty_of_a_credit_is_the_debtor() {
    // [DK 7.1.7.4] RltdPties/Dbtr, DbtrAcct, UltmtDbtr; [DK 7.1.7.5]
    // RltdAgts/DbtrAgt.
    let statement = only(STATEMENT);
    let debtor = single(entry(&statement, 0)).counterparty().unwrap();
    assert_eq!(debtor.name(), Some("Erika Mustermann"));
    assert_eq!(debtor.iban(), Some(&iban("DE17123456780000000001")));
    assert_eq!(debtor.bic().map(|bic| bic.as_str()), Some("BANKDEFFXXX"));
    assert_eq!(debtor.ultimate_name(), Some("Muster Holding"));
}

#[test]
fn the_counterparty_of_a_debit_is_the_creditor() {
    // [DK 7.1.7.4] RltdPties/Cdtr, CdtrAcct.
    let statement = only(STATEMENT);
    let creditor = single(entry(&statement, 1)).counterparty().unwrap();
    assert_eq!(creditor.name(), Some("Muster Versicherung AG"));
    assert_eq!(creditor.iban(), Some(&iban("DE87123456780000000002")));
}

#[test]
fn the_counterparty_of_a_reversal_is_the_other_side_of_what_it_reverses() {
    // A returned direct debit is a credit whose parties are those of the
    // original debit: the creditor is the counterparty (DFÜ agreement,
    // appendix 3, 8.2.4 footnote 53: "In the case of R-transactions, these
    // statements always refer to the original transaction").
    let statement = only(STATEMENT);
    let creditor = single(entry(&statement, 2)).counterparty().unwrap();
    assert_eq!(creditor.name(), Some("Muster Versicherung AG"));
}

#[test]
fn the_remittance_and_the_purpose_are_read() {
    // [DK 7.1.7.6] RmtInf/Ustrd; [DK 7.1.7] Purp/Cd.
    let statement = only(STATEMENT);
    let remittance = single(entry(&statement, 0)).remittance();
    assert_eq!(remittance.unstructured(), ["Rechnung 2026-0042 vom 10.11.2026"]);
    assert_eq!(remittance.purpose_code(), Some("GDDS"));
    assert_eq!(remittance.creditor_reference(), None);
}

#[test]
fn the_composite_proprietary_code_gives_swift_code_gvc_prima_nota_and_text_key() {
    // [DK 7.1.8.5.2]: "SWIFT transaction code + GVC + prima nota + text key
    // supplement", e.g. NRTI+109+9002/405+901.
    let statement = only(STATEMENT);
    let credit = single(entry(&statement, 0));
    assert_eq!(credit.code().proprietary(), Some("NTRF+166+9310"));
    assert_eq!((credit.code().swift(), credit.code().gvc()), (Some("NTRF"), Some(166)));
    assert_eq!(credit.code().prima_nota(), Some("9310"));
    assert_eq!(credit.code().text_key_extension(), None);
    let returned = single(entry(&statement, 2));
    assert_eq!((returned.code().swift(), returned.code().gvc()), (Some("NRTI"), Some(181)));
    assert_eq!(returned.code().text_key_extension(), Some(912));
    assert_eq!(credit.code().iso(), Some(("PMNT", "RCDT", "ESCT")));
}

#[test]
fn a_return_has_its_reason_original_amount_and_charges() {
    // [DK 7.1.7.12] RtrInf/Rsn/Cd; [DK 7.1.7.2] AmtDtls/InstdAmt, "the
    // amount instructed by the ordering party": that of the returned direct
    // debit (entry 2); [DK 7.1.8.3] Chrgs/TtlChrgsAndTaxAmt.
    let statement = only(STATEMENT);
    let returned = single(entry(&statement, 2));
    assert_eq!(returned.return_reason(), Some("MD06"));
    assert_eq!(returned.original_amount(), Some(eur(2_050)));
    assert_eq!(returned.charges(), Some(eur(300)));
    assert_eq!(single(entry(&statement, 0)).return_reason(), None);
}

#[test]
fn the_original_amount_of_a_foreign_currency_payment_is_in_its_currency() {
    // [DK 7.1.7.2] InstdAmt/Amt "in order currency" with CcyXchg (incoming
    // payment: SrcCcy the counterparty's order currency, TrgtCcy the
    // settlement currency); TxAmt/Amt in settlement currency.
    let document = variant(STATEMENT, FIRST_AMOUNT, &format!("{FIRST_AMOUNT}{FOREIGN_CURRENCY}"));
    let read = read_bytes(&document).unwrap();
    let credit = single(entry(&read.value[0], 0));
    let dollars = Amount { value: Decimal::new(18_000, 2).unwrap(), currency: Currency::new("USD").unwrap() };
    assert_eq!(credit.original_amount(), Some(dollars));
    assert_eq!(credit.amount(), Some(eur(15_534)));
}

#[test]
fn charges_without_a_total_are_the_sum_of_their_records() {
    // [DK 7.1.8.3] Chrgs: TtlChrgsAndTaxAmt [0..1], Rcrd [0..n].
    let document = variant(STATEMENT, CHARGES, SPLIT_CHARGES);
    let read = read_bytes(&document).unwrap();
    assert_eq!(single(entry(&read.value[0], 2)).charges(), Some(eur(300)));
}

/// The transaction amount of the first entry, after which `AmtDtls` follows.
const FIRST_AMOUNT: &str = "<EndToEndId>RE-2026-0042</EndToEndId>
            </Refs>
            <Amt Ccy=\"EUR\">155.34</Amt>
            <CdtDbtInd>CRDT</CdtDbtInd>
";

/// 180.00 US dollars ordered, 155.34 euro settled.
const FOREIGN_CURRENCY: &str = "            <AmtDtls>
              <InstdAmt>
                <Amt Ccy=\"USD\">180.00</Amt>
                <CcyXchg>
                  <SrcCcy>USD</SrcCcy>
                  <TrgtCcy>EUR</TrgtCcy>
                  <XchgRate>0.863</XchgRate>
                </CcyXchg>
              </InstdAmt>
              <TxAmt>
                <Amt Ccy=\"EUR\">155.34</Amt>
              </TxAmt>
            </AmtDtls>
";

/// The charges of the returned direct debit, with their total.
const CHARGES: &str = "<TtlChrgsAndTaxAmt Ccy=\"EUR\">3.00</TtlChrgsAndTaxAmt>
              <Rcrd>
                <Amt Ccy=\"EUR\">3.00</Amt>
                <CdtDbtInd>DBIT</CdtDbtInd>
              </Rcrd>";

/// The same charges in two records and without their total.
const SPLIT_CHARGES: &str = "<Rcrd>
                <Amt Ccy=\"EUR\">2.00</Amt>
                <CdtDbtInd>DBIT</CdtDbtInd>
              </Rcrd>
              <Rcrd>
                <Amt Ccy=\"EUR\">1.00</Amt>
                <CdtDbtInd>DBIT</CdtDbtInd>
              </Rcrd>";

#[test]
fn the_ultimate_creditor_of_a_debit_is_the_counterparty_s() {
    // [DK 7.1.7.4] RltdPties/UltmtCdtr: the creditor's ultimate party; the
    // creditor is the counterparty of a debit.
    let document = variant(
        STATEMENT,
        "<IBAN>DE87123456780000000002</IBAN>
                </Id>
              </CdtrAcct>",
        "<IBAN>DE87123456780000000002</IBAN>
                </Id>
              </CdtrAcct>
              <UltmtCdtr>
                <Pty>
                  <Nm>Muster Holding</Nm>
                </Pty>
              </UltmtCdtr>",
    );
    let read = read_bytes(&document).unwrap();
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    let creditor = single(entry(&read.value[0], 1)).counterparty().unwrap();
    assert_eq!(creditor.ultimate_name(), Some("Muster Holding"));
    crate::support::xsd::validate("camt.053.001.08", &document);
}
