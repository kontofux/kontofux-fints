//! What a statement says about one transaction: the lower level of an
//! entry (camt `NtryDtls/TxDtls`; the `:86:` field of MT940).

use std::fmt;

use super::Party;
use crate::types::Amount;

/// What kind of transaction an entry is, in the codes of the formats.
///
/// Both levels of the model carry one: [`Entry::code`](super::Entry::code)
/// says what the bank booked (camt `Ntry/BkTxCd`, `AddtlNtryInf`), and
/// [`TransactionDetails::code`] what each transaction is (camt
/// `TxDtls/BkTxCd`, where German banks put the composite proprietary code
/// "SWIFT code + GVC + prima nota + text key extension", DFÜ agreement
/// appendix 3, 7.1.8.5.2).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TransactionCode {
    pub(crate) domain: Option<String>,
    pub(crate) family: Option<String>,
    pub(crate) sub_family: Option<String>,
    pub(crate) proprietary: Option<String>,
    pub(crate) swift: Option<String>,
    pub(crate) gvc: Option<u16>,
    pub(crate) text_key_extension: Option<u16>,
    pub(crate) prima_nota: Option<String>,
    pub(crate) booking_text: Option<String>,
}

impl TransactionCode {
    /// The ISO 20022 bank transaction code: domain, family and sub-family
    /// (`PMNT`, `RCDT`, `ESCT` is a received SEPA credit transfer). camt
    /// only.
    pub fn iso(&self) -> Option<(&str, &str, &str)> {
        Some((self.domain.as_deref()?, self.family.as_deref()?, self.sub_family.as_deref()?))
    }

    /// The proprietary code of camt (`BkTxCd/Prtry/Cd`), as the bank sent
    /// it. German banks put the SWIFT transaction type, the business
    /// transaction code, the prima nota and the text key extension here,
    /// joined by `+`, for example `NTRF+166+9310`.
    pub fn proprietary(&self) -> Option<&str> {
        self.proprietary.as_deref()
    }

    /// The SWIFT transaction type of MT940 field `:61:` (`NTRF`, `NDDT`,
    /// …), also where camt carries it in the proprietary code.
    pub fn swift(&self) -> Option<&str> {
        self.swift.as_deref()
    }

    /// The German business transaction code ("Geschäftsvorfallcode", three
    /// digits): the start of MT940 field `:86:`, or the second part of the
    /// proprietary code of camt. 166 is a SEPA credit transfer received.
    pub fn gvc(&self) -> Option<u16> {
        self.gvc
    }

    /// The extension of the text key ("Textschlüsselergänzung", `:86:`
    /// subfield `?34`, the fourth part of the proprietary code of camt):
    /// for returns the SEPA reason as a number (901 is `AC01`).
    pub fn text_key_extension(&self) -> Option<u16> {
        self.text_key_extension
    }

    /// The journal number of German banks ("Primanota", `:86:` subfield
    /// `?10`; the third part of the proprietary code of camt, of the entry
    /// as of each transaction).
    pub fn prima_nota(&self) -> Option<&str> {
        self.prima_nota.as_deref()
    }

    /// The bank's short text for the kind of booking ("Buchungstext",
    /// `:86:` subfield `?00`; camt `AddtlNtryInf`).
    pub fn booking_text(&self) -> Option<&str> {
        self.booking_text.as_deref()
    }

    /// Whether the code says that the transaction is an R-transaction (a
    /// return, a recall, an unpaid direct debit or cheque), whose parties
    /// are those of the original payment: the business transaction codes
    /// 108 to 111, 159, 160, 181, 183 and 184 (DFÜ agreement appendix 3,
    /// 8.2.7.1), or an ISO sub-family "Reversal due to …" (`RRTN`, `RPCR`,
    /// `RCDD`, `UPDD`, `PRDD`) or "Unpaid cheque" (`URCQ`, `UPCQ`) of the
    /// external bank transaction code list (appendix 3, 7.1.8.5).
    pub fn is_return(&self) -> bool {
        const RETURN_CODES: [u16; 9] = [108, 109, 110, 111, 159, 160, 181, 183, 184];
        const RETURN_SUB_FAMILIES: [&str; 7] = ["RRTN", "RPCR", "RCDD", "UPDD", "PRDD", "URCQ", "UPCQ"];
        self.gvc.is_some_and(|code| RETURN_CODES.contains(&code))
            || self.sub_family.as_deref().is_some_and(|sub_family| RETURN_SUB_FAMILIES.contains(&sub_family))
    }
}

/// The identifiers that link a transaction to the payment it belongs to.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct References {
    pub(crate) end_to_end_id: Option<String>,
    pub(crate) mandate_id: Option<String>,
    pub(crate) creditor_id: Option<String>,
    pub(crate) payment_information_id: Option<String>,
    pub(crate) instruction_id: Option<String>,
    pub(crate) customer: Option<String>,
    pub(crate) bank: Option<String>,
}

impl References {
    /// The end-to-end identification the originator assigned (`EndToEndId`;
    /// MT `EREF+`). `NOTPROVIDED` is reported as absent.
    pub fn end_to_end_id(&self) -> Option<&str> {
        self.end_to_end_id.as_deref()
    }

    /// The mandate reference of a direct debit (`MndtId`; MT `MREF+`).
    pub fn mandate_id(&self) -> Option<&str> {
        self.mandate_id.as_deref()
    }

    /// The creditor identifier of a direct debit (the creditor's
    /// identification of scheme `SEPA` in `RltdPties`; MT `CRED+`).
    pub fn creditor_id(&self) -> Option<&str> {
        self.creditor_id.as_deref()
    }

    /// The identification of the batch the payment was submitted in
    /// (`PmtInfId`; MT `KREF+`).
    pub fn payment_information_id(&self) -> Option<&str> {
        self.payment_information_id.as_deref()
    }

    /// The instruction identification (`InstrId`).
    pub fn instruction_id(&self) -> Option<&str> {
        self.instruction_id.as_deref()
    }

    /// The reference for the account owner (MT940 `:61:` subfield 7;
    /// `NONREF` is reported as absent).
    pub fn customer(&self) -> Option<&str> {
        self.customer.as_deref()
    }

    /// The bank's reference of this transaction (`TxDtls/Refs/AcctSvcrRef`).
    /// The bank's reference of the booking is
    /// [`Entry::bank_reference`](super::Entry::bank_reference).
    pub fn bank(&self) -> Option<&str> {
        self.bank.as_deref()
    }
}

impl fmt::Debug for References {
    /// References identify payments and people: presence only.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("References")
            .field("has_end_to_end_id", &self.end_to_end_id.is_some())
            .field("has_mandate_id", &self.mandate_id.is_some())
            .field("has_creditor_id", &self.creditor_id.is_some())
            .finish_non_exhaustive()
    }
}

/// The references of a transaction without any, for views that have none.
pub(super) static NO_REFERENCES: References = References {
    end_to_end_id: None,
    mandate_id: None,
    creditor_id: None,
    payment_information_id: None,
    instruction_id: None,
    customer: None,
    bank: None,
};

/// What the payer told the payee: the remittance information.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Remittance {
    pub(crate) unstructured: Vec<String>,
    pub(crate) creditor_reference: Option<String>,
    pub(crate) purpose_code: Option<String>,
}

impl Remittance {
    /// The unstructured text ("Verwendungszweck"), in the pieces the format
    /// has: the `Ustrd` elements of camt; of MT940 the `SVWZ+` text as one
    /// piece, continued over subfields and lines without anything added,
    /// or, where `:86:` has no keywords, one piece per remittance subfield,
    /// or one piece per line where `:86:` is not structured at all.
    pub fn unstructured(&self) -> &[String] {
        &self.unstructured
    }

    /// The structured creditor reference (`Strd/CdtrRefInf/Ref`), for
    /// example an ISO 11649 reference starting with `RF`.
    pub fn creditor_reference(&self) -> Option<&str> {
        self.creditor_reference.as_deref()
    }

    /// The purpose code of the payment (`Purp/Cd`; MT `PURP+`), for example
    /// `SALA` for a salary.
    pub fn purpose_code(&self) -> Option<&str> {
        self.purpose_code.as_deref()
    }
}

impl fmt::Debug for Remittance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Remittance")
            .field("unstructured_pieces", &self.unstructured.len())
            .field("has_creditor_reference", &self.creditor_reference.is_some())
            .field("purpose_code", &self.purpose_code)
            .finish()
    }
}

/// The remittance information of a transaction without any, for views that
/// have none.
pub(super) static NO_REMITTANCE: Remittance =
    Remittance { unstructured: Vec::new(), creditor_reference: None, purpose_code: None };

/// One transaction within an [`Entry`](super::Entry): camt `TxDtls`, or
/// the `:86:` field (with the references and amounts of `:61:` that belong
/// to the transaction) of MT940.
///
/// A single booking has exactly one; a batch booking that the bank
/// itemises has one per transaction of the batch (DFÜ agreement appendix 3,
/// 7.4 case A and 7.5).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TransactionDetails {
    pub(crate) amount: Option<Amount>,
    pub(crate) code: TransactionCode,
    pub(crate) references: References,
    pub(crate) counterparty: Option<Party>,
    pub(crate) remittance: Remittance,
    pub(crate) return_reason: Option<String>,
    pub(crate) original_amount: Option<Amount>,
    pub(crate) settlement_amount: Option<Amount>,
    pub(crate) charges: Option<Amount>,
}

impl TransactionDetails {
    /// The amount of this transaction in the account's currency, signed
    /// like [`Entry::amount`](super::Entry::amount): camt `TxDtls/Amt`
    /// with `TxDtls/CdtDbtInd` (the indicator of the entry where the
    /// transaction has none). Absent where the format gives none: always
    /// for MT940, where the amount is the entry's, and for camt version 02,
    /// which has no `TxDtls/Amt`, except for the transactions of a batch
    /// whose settlement amounts are in the account's currency and add up
    /// to the amount booked. For the amount of a transaction in the flat
    /// view use [`Transaction::amount`](super::Transaction::amount).
    pub fn amount(&self) -> Option<Amount> {
        self.amount
    }

    /// The transaction codes of this transaction.
    pub fn code(&self) -> &TransactionCode {
        &self.code
    }

    /// The references.
    pub fn references(&self) -> &References {
        &self.references
    }

    /// The other side of the transaction: the debtor of a credit, the
    /// creditor of a debit.
    pub fn counterparty(&self) -> Option<&Party> {
        self.counterparty.as_ref()
    }

    /// The remittance information.
    pub fn remittance(&self) -> &Remittance {
        &self.remittance
    }

    /// The reason code of a returned or rejected payment (`RtrInf/Rsn/Cd`),
    /// for example `AC04` for a closed account. MT940 gives the reason only
    /// as a text key extension ([`TransactionCode::text_key_extension`]).
    pub fn return_reason(&self) -> Option<&str> {
        self.return_reason.as_deref()
    }

    /// The amount in the currency of the order, where it differs from the
    /// booked amount (`AmtDtls/InstdAmt`; MT `/OCMT/`). Positive.
    pub fn original_amount(&self) -> Option<Amount> {
        self.original_amount
    }

    /// The amount of the transaction in the settlement currency, after the
    /// originator's charges and before those of the account servicer
    /// (`AmtDtls/TxAmt`, DFÜ agreement appendix 3, 7.1.7.2). Not the amount
    /// booked, which may be in another currency or less the bank's fee.
    /// Positive.
    pub fn settlement_amount(&self) -> Option<Amount> {
        self.settlement_amount
    }

    /// Charges that were deducted (`Chrgs`; MT `/CHGS/`). Positive.
    pub fn charges(&self) -> Option<Amount> {
        self.charges
    }
}
