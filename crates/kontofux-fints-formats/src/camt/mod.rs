//! ISO 20022 cash management: camt.052 (account report), camt.053
//! (account statement) and camt.054 (debit and credit notification).
//!
//! The three messages have the same structure below their root: a group
//! header and one or more reports (`Rpt`), statements (`Stmt`) or
//! notifications (`Ntfctn`), each with an account, balances (`Bal`, none in
//! a notification) and entries (`Ntry`). Each report, statement or
//! notification becomes one [`Statement`], each page of one as well. FinTS
//! delivers camt.052 for both booked and pending transactions and may
//! deliver several documents in one response, one per booking day
//! ([Messages C.2.3]); [`read`] takes one document. Banks deliver camt.054
//! as a collection file that itemises a batch booked in a camt.052 or
//! camt.053 ([DK 7] "Collection files (e.g. direct debit returns,
//! resolution of bulk files)", [DK 7.4] case B).
//!
//! The rules are ISO 20022 with the profile of the German banking industry:
//! DFÜ agreement, appendix 3, chapter 7 (version 3.9 for the 2019 versions,
//! `.08`; camt.054 by its deviations from camt.053, 7.3). The model has the
//! two levels of camt: an `Ntry` becomes one [`Entry`] and each of its
//! `NtryDtls/TxDtls` one [`TransactionDetails`] (7.4, 7.5).
//!
//! | Element | Goes to |
//! |---|---|
//! | `Id`, `ElctrncSeqNb` (or else `LglSeqNb`), `AddtlStmtInf`, `AddtlRptInf`, `AddtlNtfctnInf` | [`Statement::id`], [`Statement::sequence`], [`Statement::additional_information`] |
//! | `CreDtTm` (or else that of `GrpHdr`), `FrToDt`, `TxsSummry`, `Intrst` | [`Statement::created_at`], [`Statement::period`], [`Statement::summary`] (without the totals per transaction code), [`Statement::interest`] |
//! | `Acct/Id/IBAN`, `Acct/Id/Othr/Id`, `Acct/Svcr`, `Acct/Ownr`, `Acct/Ccy` | [`Statement::account`], with the parts of an account and a bank as below; [`Statement::currency`] |
//! | `Bal/Tp/CdOrPrtry/Cd`, `Bal/Tp/SubTp/Cd` (`INTM`: interim), `Amt`, `CdtDbtInd`, `Dt`, `CdtLine` | [`Statement::balances`] |
//! | `Ntry/Amt`, `CdtDbtInd`, `RvslInd`, `Sts`, `BookgDt`, `ValDt` | [`Entry`]: amount with sign, reversal, status, dates |
//! | `Ntry/NtryRef`, `Ntry/AcctSvcrRef`, `Ntry/AddtlInfInd/MsgId` | [`Entry::reference`], [`Entry::bank_reference`], [`Entry::details_message_id`] |
//! | `Ntry/BkTxCd/Domn`, `Ntry/BkTxCd/Prtry/Cd`, `AddtlNtryInf` | [`Entry::code`], with the parts of a composite proprietary code as below |
//! | `Ntry/AmtDtls`, `Ntry/Chrgs`, `Ntry/Intrst`, `Ntry/CardTx` | [`Entry::amount_details`], [`Entry::charges`], [`Entry::interest`], [`Entry::card`] |
//! | `NtryDtls/Btch` (`MsgId`, `PmtInfId`, `NbOfTxs`, `TtlAmt`, `CdtDbtInd`) | [`Entry::batch`] |
//! | `TxDtls/Amt` and `TxDtls/CdtDbtInd` | [`TransactionDetails::amount`]; the flat view's amount of a single transaction is always the entry's ([`Transaction::amount`](crate::Transaction::amount)) |
//! | `TxDtls/AmtDtls/TxAmt/Amt` | [`TransactionDetails::settlement_amount`]: the amount in the settlement currency, before the account servicer's charges, never the amount booked; of a version-02 batch also the transactions' amounts where they are in the account's currency and add up to the entry |
//! | `TxDtls/AmtDtls/InstdAmt`, `CntrValAmt`, `AnncdPstngAmt`, `PrtryAmt`, the `CcyXchg` of each | [`TransactionDetails::original_amount`], [`counter_value`](TransactionDetails::counter_value), [`announced_amount`](TransactionDetails::announced_amount), [`proprietary_amounts`](TransactionDetails::proprietary_amounts), [`exchange_rates`](TransactionDetails::exchange_rates) |
//! | `TxDtls/BkTxCd/Domn`, `TxDtls/BkTxCd/Prtry/Cd` (`SWIFT code+GVC+prima nota+text key extension`, 7.1.8.5.2) | [`TransactionDetails::code`], with [`TransactionCode::prima_nota`] |
//! | `TxDtls/Refs/*` | [`TransactionDetails::references`] |
//! | `TxDtls/RltdPties` (`Dbtr`, `DbtrAcct`, `UltmtDbtr`, `Cdtr`, `CdtrAcct`, `UltmtCdtr`; in version 08 below `Pty`, or `Agt` for a bank), `RltdAgts` (`DbtrAgt`, `CdtrAgt`) | [`TransactionDetails::counterparty`] and [`TransactionDetails::own_party`], see below |
//! | `RltdPties/InitgPty` | [`TransactionDetails::initiating_party`] |
//! | `RltdPties/Cdtr/…/Id/PrvtId/Othr/Id` of scheme `SEPA` (7.1.7.4; camt has no `CdtrSchmeId`, the place of pain.008); `RltdPties/Dbtr/…/Othr/Id` | [`References::creditor_id`]; [`References::originator_id`] |
//! | `TxDtls/RmtInf/Ustrd`, `RmtInf/Strd` (without the lines of a document, taxes and garnishments), `Purp` | [`TransactionDetails::remittance`] |
//! | `TxDtls/RtrInf` | [`TransactionDetails::return_reason`], [`TransactionDetails::return_details`] |
//! | `TxDtls/Chrgs`: `TtlChrgsAndTaxAmt` (or the sum of the records); each `Rcrd`, in version 02 each `Chrgs` | [`TransactionDetails::charges`], [`TransactionDetails::charge_records`] |
//! | `TxDtls/Intrst`, `RltdDts`, `CardTx`, `LclInstrm`, `AddtlTxInf` | [`TransactionDetails::interest`], [`dates`](TransactionDetails::dates), [`card`](TransactionDetails::card), [`local_instrument`](TransactionDetails::local_instrument), [`additional_information`](TransactionDetails::additional_information) |
//!
//! The elements only securities and corporate transactions have
//! (`RltdPric`, `RltdQties`, `FinInstrmId`, `SfkpgAcct`, `CorpActn`,
//! `TradgPty`), `Tax`, `RltdRmtInf`, `Avlbty` and the further agents of a
//! payment are not read.
//!
//! An account is an IBAN or another identification (`Id/Othr/Id`), which is
//! taken for an IBAN where it is a valid one of a registered country and its
//! scheme (`SchmeNm`) does not say otherwise. A bank has a BIC, a number in
//! a clearing system ([`Party::bank_code`]), a name and an address.
//!
//! # The counterparty
//!
//! The counterparty is the debtor side of a credit, the creditor side of a
//! debit; of a reversal (`RvslInd`) or a return (`RtrInf`) the side of the
//! transaction it reverses, as appendix 3 has it for R-transactions (8.2.4,
//! footnote 53). The side with the IBAN of the statement's account is never
//! the counterparty, whatever a bank's coding of a return: the other side is
//! then, and where that is missing or the same account, there is none. A
//! transfer between two accounts of one holder has the other account as its
//! counterparty, since only the IBAN decides and not the name. A statement
//! that does not give the IBAN of its account leaves the sides as the
//! direction says.
//!
//! Where a bank names only the side that should be the account's own, it is
//! [`TransactionDetails::own_party`] if it has the IBAN of the statement's
//! account or the name of its holder, and the counterparty if it has another
//! IBAN (as in a return the bank does not mark). It is neither with both the
//! holder's name and another IBAN, or with neither. A virtual IBAN that leads
//! to the statement's account, named without the holder, cannot be told from
//! another account: the holder is then taken for the counterparty.
//!
//! # Versions and other documents
//!
//! [`SUPPORTED`] lists the schemas the reader accepts. The versions differ
//! in details the reader hides: version 02 names the BIC element `BIC`, the
//! status a plain code, the parties without `Pty` and the transaction
//! amount in `AmtDtls/TxAmt`; version 08 `BICFI`, `Sts/Cd`, `Pty` and
//! `TxDtls/Amt`; dates may be `Dt` or `DtTm`. The same content in either
//! version reads to the same statements. A document of another version of
//! camt.052, camt.053 or camt.054 is refused with [`ReadError::UnsupportedSchema`]
//! rather than read on the assumption that nothing relevant changed; any
//! other document (another message, another namespace, none) is
//! [`ReadError::NotRecognised`].
//!
//! # Tolerance and safety
//!
//! Elements the schemas do not have are skipped and reported
//! ([`DiagnosticKind::UnknownField`]) at the levels the reader maps
//! (`Stmt`/`Rpt`/`Ntfctn`, `Bal`, `Ntry`, `NtryDtls`, `TxDtls`, `Refs`, `RltdPties`,
//! `RmtInf`); elements of the schemas the model has no place for are
//! skipped silently; elements of another namespace than the document's are
//! never taken for elements of the schema. Unknown codes are kept where the
//! model allows and reported ([`DiagnosticKind::UnknownCode`]; a balance
//! type becomes [`BalanceKind::Other`]; an entry with an unknown status is
//! [`EntryStatus::Information`], since it is not known to be on the
//! account; `FUTR`, an ISO code the DFÜ agreement does not use, is
//! [`EntryStatus::Future`]). A missing status is reported
//! ([`DiagnosticKind::MissingField`]) and makes the entry of a camt.053,
//! which has booked entries only, booked, that of a camt.052 or camt.054
//! information; where the part of the bank's answer the document came in is
//! known, it decides (`bridge::read_statements_in`). An entry without a readable
//! amount and credit/debit indicator cannot be read: the statement records
//! it, with its text ([`Statement::unreadable`],
//! [`Unreadable::content`](crate::Unreadable::content),
//! [`Statement::is_complete`], [`DiagnosticKind::Unreadable`]). A balance
//! without them is left out and reported
//! ([`DiagnosticKind::InvalidAmount`]); an invalid IBAN or BIC is absent and
//! reported ([`DiagnosticKind::InvalidAccount`]), the text of the IBAN kept
//! as [`Party::account_number`]; a date, an amount or a rate of the less
//! common elements that is not one is absent and reported. Amounts that
//! must agree are checked and a difference reported
//! ([`DiagnosticKind::Inconsistent`]): the transactions of an entry against
//! the entry ([DK 7.1.7] sum rule), the number of transactions of a batch,
//! and the opening balance plus the booked entries against the closing
//! balance. Diagnostics name the line and the statement and entry
//! ([`Location`](crate::Location)).
//!
//! The XML parser resolves no external entities and expands no entity
//! definitions of the document: documents with a DOCTYPE are refused
//! ([`ReadError::Malformed`]), as are documents that are not well-formed
//! or contain characters XML does not allow. A document is UTF-8 or, where
//! its declaration says so, ISO 8859-1; any other declared encoding is
//! [`ReadError::UnsupportedEncoding`]. Nesting, text sizes and counts are
//! bounded by [`Limits`] ([`ReadError::TooLarge`]): the depth by
//! [`Limits::max_depth`], each text and attribute value by
//! [`Limits::max_text_len`], one entry by [`Limits::max_nodes`],
//! `Stmt`/`Rpt`/`Ntfctn` by [`Limits::max_statements`] and `Ntry` by
//! [`Limits::max_entries`]. The reader is a pure function of its input; it
//! holds one entry at a time as a tree, skips what it does not need without
//! building it, and never holds the whole document.

mod amounts;
mod details;
mod entry;
mod parties;
mod raw;
mod remittance;
mod statement;
pub(crate) mod values;

use crate::diag::{DiagnosticKind, LimitKind, Limits, Read, ReadError, Recorder};
use crate::iso20022::{Message, Schema};
#[cfg(doc)]
use crate::model::{BalanceKind, Entry, EntryStatus, References, TransactionCode, TransactionDetails};
use crate::model::{DateTime, Party, Statement, check};
use crate::xml::{self, Reader, Start};

/// The schemas the reader accepts: camt.052, camt.053 and camt.054 in the
/// versions German banks use (02 until 2025, 08 since, [DK 7]).
pub const SUPPORTED: [Schema; 6] = [
    Schema::known(Message::Camt052, 1, 8),
    Schema::known(Message::Camt052, 1, 2),
    Schema::known(Message::Camt053, 1, 8),
    Schema::known(Message::Camt053, 1, 2),
    Schema::known(Message::Camt054, 1, 8),
    Schema::known(Message::Camt054, 1, 2),
];

/// Reads a camt.052, camt.053 or camt.054 document: every report,
/// statement or notification in it, as one [`Statement`] each.
///
/// `document` is untrusted input, bounded by `limits`.
///
/// # Errors
///
/// [`ReadError`] if the document as a whole cannot be read: not this format, an unsupported schema,
/// broken beyond what the reader tolerates, or beyond `limits`. What is read despite deviations
/// comes with its diagnostics instead.
pub fn read(document: &[u8], limits: &Limits) -> Result<Read<Vec<Statement>>, ReadError> {
    read_noting(document, limits).map(|(read, _)| read)
}

/// [`read`] with the entries whose status is not the bank's word.
pub(crate) fn read_noting(
    document: &[u8],
    limits: &Limits,
) -> Result<(Read<Vec<Statement>>, UnstatedEntries), ReadError> {
    if document.len() > limits.max_len {
        return Err(ReadError::TooLarge(LimitKind::Len));
    }
    let document = xml::utf8(document)?;
    let mut xml = Reader::new(&document, limits);
    xml::check_root(&xml.root()?, &SUPPORTED)?;
    let mut walk = Walk {
        recorder: Recorder::new(limits),
        statements: Vec::new(),
        entries: 0,
        unstated: Vec::new(),
        created_at: None,
        limits,
    };
    while let Some(start) = xml.next_child()? {
        let kind = match start.name.as_str() {
            "BkToCstmrStmt" => Kind::Statement,
            "BkToCstmrAcctRpt" => Kind::Report,
            "BkToCstmrDbtCdtNtfctn" => Kind::Notification,
            _ => {
                walk.recorder.report(
                    DiagnosticKind::UnknownField,
                    Some(start.line),
                    format!("Document/{}", start.name),
                );
                xml.skip(start)?;
                continue;
            }
        };
        walk.message(&mut xml, kind)?;
    }
    xml.finish()?;
    Ok((walk.recorder.finish(walk.statements), walk.unstated))
}

/// Why the status of an entry is not the bank's word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unstated {
    /// The entry has none, or an empty one.
    Missing,
    /// The reader does not know its code.
    Unknown,
}

/// The entries without a status the reader knows, by the position of their
/// statement and their own, in document order. Kept apart from the
/// diagnostics, whose number is bounded: what depends on it must hold for
/// every entry.
pub(crate) type UnstatedEntries = Vec<((usize, usize), Unstated)>;

/// Which message a document is: its statements are booked by definition,
/// its reports and notifications may announce entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// camt.053, `BkToCstmrStmt`.
    Statement,
    /// camt.052, `BkToCstmrAcctRpt`.
    Report,
    /// camt.054, `BkToCstmrDbtCdtNtfctn`.
    Notification,
}

/// What an entry takes from its statement.
#[derive(Debug, Clone, Copy)]
pub(super) struct Context<'a> {
    pub kind: Kind,
    /// The account of the statement: never the counterparty.
    pub account: &'a Party,
}

/// The state of one read.
struct Walk<'a> {
    recorder: Recorder,
    statements: Vec<Statement>,
    entries: usize,
    unstated: UnstatedEntries,
    /// When the message was created (`GrpHdr/CreDtTm`).
    created_at: Option<DateTime>,
    limits: &'a Limits,
}

impl Walk<'_> {
    /// The children of the message element: the group header, the
    /// statements, reports or notifications, supplementary data.
    fn message(&mut self, xml: &mut Reader<'_>, kind: Kind) -> Result<(), ReadError> {
        while let Some(start) = xml.next_child()? {
            match start.name.as_str() {
                "Stmt" | "Rpt" | "Ntfctn" => {
                    if self.statements.len() >= self.limits.max_statements {
                        return Err(ReadError::TooLarge(LimitKind::Statements));
                    }
                    self.recorder.at_statement(self.statements.len());
                    let mut statement = self.statement(xml, &start, kind)?;
                    statement.more.created_at = statement.more.created_at.or(self.created_at);
                    self.statements.push(statement);
                }
                "GrpHdr" => self.header(xml)?,
                "SplmtryData" => xml.skip(start)?,
                other => {
                    self.recorder.report(DiagnosticKind::UnknownField, Some(start.line), other.to_owned());
                    xml.skip(start)?;
                }
            }
        }
        Ok(())
    }

    /// `GrpHdr`, of which only the time the message was created is read.
    fn header(&mut self, xml: &mut Reader<'_>) -> Result<(), ReadError> {
        while let Some(start) = xml.next_child()? {
            if start.name != "CreDtTm" {
                xml.skip(start)?;
                continue;
            }
            let node = xml.node(start)?;
            self.created_at = values::date_time(&node);
            if self.created_at.is_none() {
                self.recorder.report(DiagnosticKind::InvalidDate, Some(node.line), "GrpHdr/CreDtTm");
            }
        }
        Ok(())
    }

    /// One `Stmt`, `Rpt` or `Ntfctn`, its entries read one at a time.
    fn statement(&mut self, xml: &mut Reader<'_>, start: &Start, kind: Kind) -> Result<Statement, ReadError> {
        let (path, line) = (start.name.as_str(), Some(start.line));
        let mut result = Statement::empty();
        while let Some(start) = xml.next_child()? {
            if start.name != "Ntry" {
                let node = xml.node(start)?;
                statement::apply(&mut result, &node, path, &mut self.recorder);
                continue;
            }
            self.entries = self.entries.saturating_add(1);
            if self.entries > self.limits.max_entries {
                return Err(ReadError::TooLarge(LimitKind::Entries));
            }
            let node = xml.node(start)?;
            self.recorder.at_entry(Some(result.entries.len()));
            let context = Context { kind, account: &result.account };
            match entry::entry(&node, &context, &mut self.recorder) {
                Ok(entry) => {
                    if let Some(why) = entry::unstated(&node) {
                        self.unstated.push(((self.statements.len(), result.entries.len()), why));
                    }
                    result.entries.push(entry);
                }
                Err(unreadable) => result.unreadable.push(unreadable),
            }
            self.recorder.at_entry(None);
        }
        if check::balances_add_up(&result) == Some(false) {
            self.recorder.report(DiagnosticKind::Inconsistent, line, format!("{path}/Bal"));
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_supported_schemas_are_the_ones_banks_use() {
        let names: Vec<String> = SUPPORTED.iter().map(Schema::to_string).collect();
        assert_eq!(
            names,
            [
                "camt.052.001.08",
                "camt.052.001.02",
                "camt.053.001.08",
                "camt.053.001.02",
                "camt.054.001.08",
                "camt.054.001.02"
            ]
        );
    }

    #[test]
    fn the_input_is_bounded_before_it_is_parsed() {
        let tiny = Limits { max_len: 4, ..Limits::default() };
        assert_eq!(read(b"<Document/>", &tiny), Err(ReadError::TooLarge(LimitKind::Len)));
    }

    #[test]
    fn a_minimal_statement_is_read() {
        let document = br#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.053.001.08"><BkToCstmrStmt>
            <Stmt><Id>S</Id><Ntry><Amt Ccy="EUR">1.00</Amt><CdtDbtInd>DBIT</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts>
            </Ntry></Stmt></BkToCstmrStmt></Document>"#;
        let read = read(document, &Limits::default()).unwrap();
        assert!(read.is_clean(), "{:?}", read.diagnostics);
        let entry = &read.value[0].entries()[0];
        assert_eq!(entry.amount().value.to_minor_units(2), Some(-100));
        assert!(entry.transactions().is_empty());
    }

    #[test]
    fn an_entry_without_amount_or_indicator_is_recorded_as_unreadable() {
        let document = br#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.052.001.02"><BkToCstmrAcctRpt>
            <Rpt><Ntry><Amt Ccy="EUR">1.00</Amt><Sts>BOOK</Sts></Ntry><Ntry><Amt>1</Amt><CdtDbtInd>CRDT</CdtDbtInd>
            </Ntry><Ntry><Amt Ccy="EUR">2.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts>XXXX</Sts></Ntry></Rpt>
            </BkToCstmrAcctRpt></Document>"#;
        let read = read(document, &Limits::default()).unwrap();
        let kinds: Vec<_> = read.diagnostics.iter().map(|diagnostic| diagnostic.kind).collect();
        assert_eq!(kinds, [DiagnosticKind::Unreadable, DiagnosticKind::Unreadable, DiagnosticKind::UnknownCode]);
        let statement = &read.value[0];
        assert_eq!(statement.entries().len(), 1);
        assert_eq!(statement.entries()[0].status(), crate::model::EntryStatus::Information);
        assert!(!statement.is_complete());
        let positions: Vec<_> = statement.unreadable().iter().map(|unreadable| unreadable.location.entry).collect();
        assert_eq!(positions, [Some(0), Some(0)]);
        assert_eq!(statement.unreadable()[1].location.line, Some(2));
    }
}
