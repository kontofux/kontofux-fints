//! The business transactions the mock bank knows, and whether it demands
//! strong customer authentication for them.

use kontofux_fints::types::SegmentId;

/// A business transaction, named from the bank's side: one request segment
/// of the standard [Messages C], or one of the dialog's own requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Transaction {
    /// SEPA account list, `HKSPA` [Messages C.10.1].
    Accounts,
    /// Balance, `HKSAL` [Messages C.2.1.2].
    Balance,
    /// Account transactions in MT940, `HKKAZ` [Messages C.2.1.1.1].
    StatementMt940,
    /// Account transactions in camt, `HKCAZ` [Messages C.2.3.1.1.1].
    StatementCamt,
    /// The transactions not booked yet, `HKVMK` [Messages C.2.1.1.5].
    PendingTransactions,
    /// The user's TAN media, `HKTAB` [PINTAN C.3.1].
    TanMedia,
    /// SEPA credit transfer, `HKCCS` [Messages C.10.2.1].
    CreditTransfer,
    /// SEPA instant payment, `HKIPZ` [Messages C.10.2.9.1].
    InstantTransfer,
    /// The accounts kept as recipients of internal transfers, `HKCUB`
    /// [Messages C.10.2.8.2.1].
    RecipientAccounts,
    /// SEPA transfer to one of those accounts, `HKCUM` [Messages
    /// C.10.2.8.2.2].
    InternalTransfer,
    /// Scheduled SEPA credit transfer, `HKCSE` [Messages C.10.2.2.1].
    ScheduledTransfer,
    /// The pending scheduled SEPA credit transfers, `HKCSB` [Messages
    /// C.10.2.2.3].
    ScheduledTransfers,
    /// Change a scheduled SEPA credit transfer, `HKCSA` [Messages C.10.2.2.2].
    ModifyScheduledTransfer,
    /// Delete a scheduled SEPA credit transfer, `HKCSL` [Messages C.10.2.2.4].
    DeleteScheduledTransfer,
    /// SEPA batch transfer, `HKCCM` [Messages C.10.3.1.1].
    BatchTransfer,
    /// SEPA instant payment batch, `HKIPM` [Messages C.10.3.5.1].
    InstantBatchTransfer,
    /// Create a SEPA standing order, `HKCDE` [Messages C.10.2.3.1].
    CreateStandingOrder,
    /// List the SEPA standing orders, `HKCDB` [Messages C.10.2.3.4].
    StandingOrders,
    /// Modify a SEPA standing order, `HKCDN` [Messages C.10.2.3.2].
    ModifyStandingOrder,
    /// Delete a SEPA standing order, `HKCDL` [Messages C.10.2.3.6].
    DeleteStandingOrder,
    /// Suspend a SEPA standing order, `HKCDU` [Messages C.10.2.3.3].
    SuspendStandingOrder,
    /// Status of an instant payment, `HKIPS` [Messages C.10.2.9.2].
    InstantStatus,
    /// Waiving the Verification of Payee for a batch, `HKVOO`
    /// [VOP C.10.7.2]. Offered (`HIVOOS`) for the batches; permitted per
    /// account in the user parameter data.
    PayeeOptOut,
    /// SEPA core direct debit, `HKDSE` [Messages C.10.2.5.4].
    DirectDebit,
    /// SEPA B2B direct debit, `HKBSE` [Messages C.10.2.6.2].
    B2bDirectDebit,
    /// Batch of SEPA core direct debits, `HKDME` [Messages C.10.3.2.2].
    BatchDirectDebit,
    /// Batch of SEPA B2B direct debits, `HKBME` [Messages C.10.3.3.2].
    B2bBatchDirectDebit,
    /// The pending SEPA core direct debits, `HKDBS` [Messages C.10.2.5.4.5].
    ScheduledDebits,
    /// The pending SEPA B2B direct debits, `HKBBS` [Messages C.10.2.6.2.4].
    ScheduledB2bDebits,
    /// The pending batches of SEPA core direct debits, `HKDMB` [Messages C.10.3.2.2.4].
    DebitBatches,
    /// The pending batches of SEPA B2B direct debits, `HKBMB` [Messages C.10.3.3.2.3].
    B2bDebitBatches,
    /// Change of a pending SEPA core direct debit, `HKDSA` [Messages C.10.2.5.4.4].
    ModifyDirectDebit,
    /// Change of a pending SEPA B2B direct debit, `HKBSA` [Messages C.10.2.6.2.3].
    ModifyB2bDirectDebit,
    /// Cancellation of a pending SEPA core direct debit, `HKDSL` [Messages C.10.2.5.4.7].
    CancelDirectDebit,
    /// Cancellation of a pending SEPA B2B direct debit, `HKBSL` [Messages C.10.2.6.2.6].
    CancelB2bDirectDebit,
    /// Cancellation of a pending batch of SEPA core direct debits, `HKDML` [Messages C.10.3.2.2.5].
    CancelDebitBatch,
    /// Cancellation of a pending batch of SEPA B2B direct debits, `HKBML` [Messages C.10.3.3.2.4].
    CancelB2bDebitBatch,
    /// The direct debits the payer can return, `HKDSB` [Messages C.10.2.5.3].
    ReturnableDebits,
    /// Return of a direct debit by its payer, `HKDSW` [Messages C.10.2.5.2].
    ReturnDirectDebit,
    /// The payees the user trusts, `HKPWB` [Messages C.11.4.3].
    TrustedPayees,
    /// Adding a trusted payee, `HKPWE` [Messages C.11.4.1].
    AddTrustedPayee,
    /// Changing a trusted payee, `HKPWA` [Messages C.11.4.2].
    ChangeTrustedPayee,
    /// Removing a trusted payee, `HKPWL` [Messages C.11.4.4].
    RemoveTrustedPayee,
    /// The user's exemption orders, `HKFRD` [Messages C.9.1.1].
    ExemptionOrders,
    /// Submitting an exemption order, `HKFRA` [Messages C.9.1.2].
    CreateExemptionOrder,
    /// Changing an exemption order, `HKFRN` [Messages C.9.1.3].
    ChangeExemptionOrder,
    /// Deleting an exemption order, `HKFRL` [Messages C.9.1.4].
    DeleteExemptionOrder,
    /// Electronic statement, `HKEKA` [Messages C.2.1.1.3].
    ElectronicStatement,
    /// Electronic statement as PDF, `HKEKP` [Messages C.2.5].
    ElectronicStatementPdf,
    /// Electronic statement as camt.053, `HKECA` [Messages C.2.3.1.2.1].
    ElectronicStatementCamt,
    /// Overview of the electronic statements, `HKKAU` [Messages C.2.1.1.4].
    StatementOverview,
    /// Acknowledgement of receipt, `HKQTG` [Messages C.9.4].
    Receipt,
    /// PIN change, `HKPAE` [PINTAN C.1.1].
    ChangePin,
    /// PIN lock, `HKPSP` [PINTAN C.2.2].
    LockPin,
    /// Lifting a PIN lock, `HKPSA` [PINTAN C.2.3].
    UnlockPin,
    /// Registering a mobile phone, `HKMTR` [PINTAN C.3.4.1].
    RegisterMobile,
    /// Registering a mobile phone under the second identifier, `HKMTS`
    /// [PINTAN C.3.4.1.1].
    RegisterMobileSecond,
    /// Activating a mobile phone, `HKMTF` [PINTAN C.3.4.2].
    ActivateMobile,
    /// Changing a mobile phone, `HKMTA` [PINTAN C.3.4.3].
    ChangeMobile,
    /// Changing a mobile phone under the second identifier, `HKMTB`
    /// [PINTAN C.3.4.3.1].
    ChangeMobileSecond,
    /// Deactivating or deleting a TAN medium, `HKTML` [PINTAN C.3.4.4].
    RemoveTanMedium,
    /// Activating a TAN generator, `HKTAU` [PINTAN C.3.2].
    ActivateTanGenerator,
    /// Synchronising a TAN generator, `HKTSY` [PINTAN C.3.3].
    SynchronizeTanGenerator,
    /// Depot statement, `HKWPD` [Messages C.4.3.1].
    DepotStatement,
    /// Depot transactions, `HKWDU` [Messages C.4.3.2].
    DepotTransactions,
    /// Securities order, `HKWPO` [Messages C.4.1.2.3].
    SecuritiesOrder,
    /// Order status, `HKWSO` [Messages C.4.2.2.3].
    SecuritiesOrderStatus,
    /// Change of a securities order, `HKWOA` [Messages C.4.1.3.2].
    ChangeSecuritiesOrder,
    /// Cancellation of a securities order, `HKWPS` [Messages C.4.1.4].
    CancelSecuritiesOrder,
}

impl Transaction {
    /// Every transaction the mock bank knows.
    pub const ALL: [Self; 69] = [
        Self::Accounts,
        Self::Balance,
        Self::StatementMt940,
        Self::StatementCamt,
        Self::PendingTransactions,
        Self::TanMedia,
        Self::CreditTransfer,
        Self::InstantTransfer,
        Self::RecipientAccounts,
        Self::InternalTransfer,
        Self::ScheduledTransfer,
        Self::ScheduledTransfers,
        Self::ModifyScheduledTransfer,
        Self::DeleteScheduledTransfer,
        Self::BatchTransfer,
        Self::InstantBatchTransfer,
        Self::CreateStandingOrder,
        Self::StandingOrders,
        Self::ModifyStandingOrder,
        Self::DeleteStandingOrder,
        Self::SuspendStandingOrder,
        Self::InstantStatus,
        Self::PayeeOptOut,
        Self::DirectDebit,
        Self::B2bDirectDebit,
        Self::BatchDirectDebit,
        Self::B2bBatchDirectDebit,
        Self::ScheduledDebits,
        Self::ScheduledB2bDebits,
        Self::DebitBatches,
        Self::B2bDebitBatches,
        Self::ModifyDirectDebit,
        Self::ModifyB2bDirectDebit,
        Self::CancelDirectDebit,
        Self::CancelB2bDirectDebit,
        Self::CancelDebitBatch,
        Self::CancelB2bDebitBatch,
        Self::ReturnableDebits,
        Self::ReturnDirectDebit,
        Self::TrustedPayees,
        Self::AddTrustedPayee,
        Self::ChangeTrustedPayee,
        Self::RemoveTrustedPayee,
        Self::ExemptionOrders,
        Self::CreateExemptionOrder,
        Self::ChangeExemptionOrder,
        Self::DeleteExemptionOrder,
        Self::ElectronicStatement,
        Self::ElectronicStatementPdf,
        Self::ElectronicStatementCamt,
        Self::StatementOverview,
        Self::Receipt,
        Self::ChangePin,
        Self::LockPin,
        Self::UnlockPin,
        Self::RegisterMobile,
        Self::RegisterMobileSecond,
        Self::ActivateMobile,
        Self::ChangeMobile,
        Self::ChangeMobileSecond,
        Self::RemoveTanMedium,
        Self::ActivateTanGenerator,
        Self::SynchronizeTanGenerator,
        Self::DepotStatement,
        Self::DepotTransactions,
        Self::SecuritiesOrder,
        Self::SecuritiesOrderStatus,
        Self::ChangeSecuritiesOrder,
        Self::CancelSecuritiesOrder,
    ];

    /// The request segment.
    pub const fn segment(self) -> SegmentId {
        SegmentId::from_static(match self {
            Self::Accounts => "HKSPA",
            Self::Balance => "HKSAL",
            Self::StatementMt940 => "HKKAZ",
            Self::StatementCamt => "HKCAZ",
            Self::PendingTransactions => "HKVMK",
            Self::TanMedia => "HKTAB",
            Self::CreditTransfer => "HKCCS",
            Self::InstantTransfer => "HKIPZ",
            Self::RecipientAccounts => "HKCUB",
            Self::InternalTransfer => "HKCUM",
            Self::ScheduledTransfer => "HKCSE",
            Self::ScheduledTransfers => "HKCSB",
            Self::ModifyScheduledTransfer => "HKCSA",
            Self::DeleteScheduledTransfer => "HKCSL",
            Self::BatchTransfer => "HKCCM",
            Self::InstantBatchTransfer => "HKIPM",
            Self::CreateStandingOrder => "HKCDE",
            Self::StandingOrders => "HKCDB",
            Self::ModifyStandingOrder => "HKCDN",
            Self::DeleteStandingOrder => "HKCDL",
            Self::SuspendStandingOrder => "HKCDU",
            Self::InstantStatus => "HKIPS",
            Self::PayeeOptOut => "HKVOO",
            Self::DirectDebit => "HKDSE",
            Self::B2bDirectDebit => "HKBSE",
            Self::BatchDirectDebit => "HKDME",
            Self::B2bBatchDirectDebit => "HKBME",
            Self::ScheduledDebits => "HKDBS",
            Self::ScheduledB2bDebits => "HKBBS",
            Self::DebitBatches => "HKDMB",
            Self::B2bDebitBatches => "HKBMB",
            Self::ModifyDirectDebit => "HKDSA",
            Self::ModifyB2bDirectDebit => "HKBSA",
            Self::CancelDirectDebit => "HKDSL",
            Self::CancelB2bDirectDebit => "HKBSL",
            Self::CancelDebitBatch => "HKDML",
            Self::CancelB2bDebitBatch => "HKBML",
            Self::ReturnableDebits => "HKDSB",
            Self::ReturnDirectDebit => "HKDSW",
            Self::TrustedPayees => "HKPWB",
            Self::AddTrustedPayee => "HKPWE",
            Self::ChangeTrustedPayee => "HKPWA",
            Self::RemoveTrustedPayee => "HKPWL",
            Self::ExemptionOrders => "HKFRD",
            Self::CreateExemptionOrder => "HKFRA",
            Self::ChangeExemptionOrder => "HKFRN",
            Self::DeleteExemptionOrder => "HKFRL",
            Self::ElectronicStatement => "HKEKA",
            Self::ElectronicStatementPdf => "HKEKP",
            Self::ElectronicStatementCamt => "HKECA",
            Self::StatementOverview => "HKKAU",
            Self::Receipt => "HKQTG",
            Self::ChangePin => "HKPAE",
            Self::LockPin => "HKPSP",
            Self::UnlockPin => "HKPSA",
            Self::RegisterMobile => "HKMTR",
            Self::RegisterMobileSecond => "HKMTS",
            Self::ActivateMobile => "HKMTF",
            Self::ChangeMobile => "HKMTA",
            Self::ChangeMobileSecond => "HKMTB",
            Self::RemoveTanMedium => "HKTML",
            Self::ActivateTanGenerator => "HKTAU",
            Self::SynchronizeTanGenerator => "HKTSY",
            Self::DepotStatement => "HKWPD",
            Self::DepotTransactions => "HKWDU",
            Self::SecuritiesOrder => "HKWPO",
            Self::SecuritiesOrderStatus => "HKWSO",
            Self::ChangeSecuritiesOrder => "HKWOA",
            Self::CancelSecuritiesOrder => "HKWPS",
        })
    }

    /// Whether the transaction submits an order that the bank executes:
    /// a payment or a change of what the bank keeps for the user.
    pub const fn is_order(self) -> bool {
        matches!(
            self,
            Self::CreditTransfer
                | Self::InstantTransfer
                | Self::InternalTransfer
                | Self::ScheduledTransfer
                | Self::ModifyScheduledTransfer
                | Self::DeleteScheduledTransfer
                | Self::BatchTransfer
                | Self::InstantBatchTransfer
                | Self::CreateStandingOrder
                | Self::ModifyStandingOrder
                | Self::DeleteStandingOrder
                | Self::SuspendStandingOrder
                | Self::DirectDebit
                | Self::B2bDirectDebit
                | Self::BatchDirectDebit
                | Self::B2bBatchDirectDebit
                | Self::ModifyDirectDebit
                | Self::ModifyB2bDirectDebit
                | Self::CancelDirectDebit
                | Self::CancelB2bDirectDebit
                | Self::CancelDebitBatch
                | Self::CancelB2bDebitBatch
                | Self::ReturnDirectDebit
                | Self::AddTrustedPayee
                | Self::ChangeTrustedPayee
                | Self::RemoveTrustedPayee
                | Self::CreateExemptionOrder
                | Self::ChangeExemptionOrder
                | Self::DeleteExemptionOrder
                | Self::SecuritiesOrder
                | Self::ChangeSecuritiesOrder
                | Self::CancelSecuritiesOrder
        )
    }

    /// Whether the transaction changes how the user authenticates: a new
    /// PIN, a lifted lock, a new or changed TAN medium. PSD2 demands strong
    /// customer authentication for them [PINTAN C.1.1 "Hinweis"]; locking,
    /// activating a phone with its code and synchronising a generator need
    /// none [PINTAN C.2.2, B.4.3.1.4].
    pub const fn changes_credentials(self) -> bool {
        matches!(
            self,
            Self::ChangePin
                | Self::UnlockPin
                | Self::RegisterMobile
                | Self::RegisterMobileSecond
                | Self::ChangeMobile
                | Self::ChangeMobileSecond
                | Self::RemoveTanMedium
                | Self::ActivateTanGenerator
        )
    }

    /// Whether the transaction belongs to the securities business
    /// [Messages C.4]: the mock bank permits it on depots only, and on
    /// depots nothing else.
    pub const fn is_securities(self) -> bool {
        matches!(
            self,
            Self::DepotStatement
                | Self::DepotTransactions
                | Self::SecuritiesOrder
                | Self::SecuritiesOrderStatus
                | Self::ChangeSecuritiesOrder
                | Self::CancelSecuritiesOrder
        )
    }

    /// Whether the transaction belongs to the user and to no account ("Es
    /// besteht kein direkter Kontobezug" [Messages C.11.4]; an exemption
    /// order holds for all accounts [Messages C.9.1.2]).
    pub const fn is_of_the_user(self) -> bool {
        matches!(
            self,
            Self::TrustedPayees
                | Self::AddTrustedPayee
                | Self::ChangeTrustedPayee
                | Self::RemoveTrustedPayee
                | Self::ExemptionOrders
                | Self::CreateExemptionOrder
                | Self::ChangeExemptionOrder
                | Self::DeleteExemptionOrder
        )
    }

    /// Whether Verification of Payee applies: a credit transfer of some
    /// kind [VOP C.10.7].
    pub const fn is_credit_transfer(self) -> bool {
        matches!(
            self,
            Self::CreditTransfer
                | Self::InstantTransfer
                | Self::ScheduledTransfer
                | Self::BatchTransfer
                | Self::InstantBatchTransfer
        )
    }

    /// What the mock bank demands for the transaction unless the scenario
    /// says otherwise: strong customer authentication for orders, none for
    /// reading.
    pub const fn default_sca(self) -> Sca {
        if self.is_order() || self.changes_credentials() { Sca::Required } else { Sca::NotRequired }
    }
}

/// Whether the bank demands strong customer authentication for a request
/// [PINTAN B.4.3].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Sca {
    /// No `HKTAN` needed ("TAN erforderlich" = N in `HIPINS`).
    NotRequired,
    /// A TAN or an approval is demanded (return code 0030 or 3955).
    Required,
    /// `HKTAN` is expected, but the bank exempts the request from strong
    /// customer authentication (return code 3076) and executes it at once.
    Exempt,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_transaction_has_its_own_segment() {
        let mut segments: Vec<_> = Transaction::ALL.iter().map(|t| t.segment()).collect();
        segments.sort();
        segments.dedup();
        assert_eq!(segments.len(), Transaction::ALL.len());
    }

    #[test]
    fn orders_need_authentication_by_default_and_reading_does_not() {
        assert_eq!(Transaction::CreditTransfer.default_sca(), Sca::Required);
        assert_eq!(Transaction::StandingOrders.default_sca(), Sca::NotRequired);
        assert!(Transaction::InstantTransfer.is_credit_transfer());
        assert!(!Transaction::DeleteStandingOrder.is_credit_transfer());
    }
}
