//! What the bank offers the user, asked in banking terms instead of
//! segment versions (docs/API.md §5.3).
//!
//! The answers come from the parameter data in the state: the bank's
//! catalogue of transactions (BPD, Formals D.6), whether each needs a TAN
//! (`HIPINS`, PINTAN B.8.1) and what the user parameter data permit for an
//! account (UPD, Formals E). A new segment version is an internal mapping:
//! it never changes these types.

use super::{AccessState, Account, ParametersAge, Permission};
use crate::types::SegmentId;

/// A banking service, independent of the segments that carry it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Service {
    /// The balance of an account (`HKSAL`).
    Balance,
    /// The transactions of an account (`HKKAZ`, `HKCAZ`).
    Statement,
    /// The transactions of an account not booked yet, asked for on their
    /// own (`HKVMK`): banks offer it beside [`Service::Statement`], whose
    /// answer may or may not carry them too.
    PendingTransactions,
    /// A SEPA credit transfer (`HKCCS`).
    Transfer,
    /// A transfer to one of the accounts the bank keeps as recipients for
    /// the account, usually the user's own at the same bank ("SEPA-Übertrag",
    /// `HKCUM`); banks often need no TAN for it. Offered only where the
    /// bank also lists those accounts (`HKCUB`), because the list has to
    /// be read before a transfer.
    InternalTransfer,
    /// An instant credit transfer (`HKIPZ`).
    InstantTransfer,
    /// The status of an instant credit transfer (`HKIPS`).
    InstantStatus,
    /// A credit transfer on a later date (`HKCSE`).
    ScheduledTransfer,
    /// Several credit transfers as one batch (`HKCCM`).
    BatchTransfer,
    /// Several instant credit transfers as one batch (`HKIPM`).
    InstantBatchTransfer,
    /// Standing orders: list and create (`HKCDB`, `HKCDE`).
    StandingOrders,
    /// SEPA core direct debits (`HKDSE`, `HKDME`).
    DirectDebitCore,
    /// SEPA business-to-business direct debits (`HKBSE`, `HKBME`).
    DirectDebitB2b,
    /// The direct debits of an account the payer can return (`HKDSB`).
    ReturnableDebits,
    /// Returning a direct debit as its payer ("Lastschriftwiderspruch",
    /// `HKDSW`): banks may offer it without [`Service::ReturnableDebits`],
    /// for debits the user knows from a statement
    /// ([`Capabilities::debit_returns`]).
    DebitReturn,
    /// The payees the user trusts ("PSD2 Whitelist", `HKPWB`), whom the bank
    /// may pay without a TAN. This service and the next three belong to the
    /// user, not to an account: they are offered if the user parameter data
    /// permit them for any account or for none in particular.
    TrustedPayees,
    /// Adding a trusted payee (`HKPWE`).
    AddTrustedPayee,
    /// Changing a trusted payee (`HKPWA`,
    /// [`Capabilities::trusted_payee_changes`]).
    ChangeTrustedPayee,
    /// Removing a trusted payee (`HKPWL`).
    RemoveTrustedPayee,
    /// The user's exemption orders for the tax on investment income
    /// ("Freistellungsaufträge", `HKFRD`). This service and the next three
    /// belong to the user, too.
    ExemptionOrders,
    /// Submitting an exemption order (`HKFRA`).
    CreateExemptionOrder,
    /// Changing an exemption order (`HKFRN`).
    ChangeExemptionOrder,
    /// Deleting an exemption order (`HKFRL`).
    DeleteExemptionOrder,
    /// Electronic account statements (`HKEKA`, `HKEKP`).
    ElectronicStatements,
    /// The securities of a depot (`HKWPD`).
    Securities,
    /// The transactions of a depot (`HKWDU`).
    SecuritiesTransactions,
    /// The list of the user's TAN media (`HKTAB`).
    TanMedia,
    /// Changing the PIN (`HKPAE`).
    PinChange,
    /// Locking the user's access to online banking (`HKPSP`). This service
    /// and [`Service::PinUnlock`] belong to the user, and the user parameter
    /// data make no difference: the library sends them wherever the bank
    /// offers them, because they must work where nothing else does.
    AccessLock,
    /// Lifting a lock of the PIN (`HKPSA`).
    PinUnlock,
}

impl Service {
    /// The request segments that carry the service; it is offered if the
    /// bank offers one of them.
    fn segments(self) -> impl Iterator<Item = SegmentId> {
        let names: &[&'static str] = match self {
            Self::Balance => &["HKSAL"],
            Self::Statement => &["HKKAZ", "HKCAZ"],
            Self::PendingTransactions => &["HKVMK"],
            Self::Transfer => &["HKCCS"],
            Self::InternalTransfer => &["HKCUM"],
            Self::InstantTransfer => &["HKIPZ"],
            Self::InstantStatus => &["HKIPS"],
            Self::ScheduledTransfer => &["HKCSE"],
            Self::BatchTransfer => &["HKCCM"],
            Self::InstantBatchTransfer => &["HKIPM"],
            Self::StandingOrders => &["HKCDB", "HKCDE"],
            Self::DirectDebitCore => &["HKDSE", "HKDME"],
            Self::DirectDebitB2b => &["HKBSE", "HKBME"],
            Self::ReturnableDebits => &["HKDSB"],
            Self::DebitReturn => &["HKDSW"],
            Self::TrustedPayees => &["HKPWB"],
            Self::AddTrustedPayee => &["HKPWE"],
            Self::ChangeTrustedPayee => &["HKPWA"],
            Self::RemoveTrustedPayee => &["HKPWL"],
            Self::ExemptionOrders => &["HKFRD"],
            Self::CreateExemptionOrder => &["HKFRA"],
            Self::ChangeExemptionOrder => &["HKFRN"],
            Self::DeleteExemptionOrder => &["HKFRL"],
            Self::ElectronicStatements => &["HKEKA", "HKEKP"],
            Self::Securities => &["HKWPD"],
            Self::SecuritiesTransactions => &["HKWDU"],
            Self::TanMedia => &["HKTAB"],
            Self::PinChange => &["HKPAE"],
            Self::AccessLock => &["HKPSP"],
            Self::PinUnlock => &["HKPSA"],
        };
        names.iter().map(|name| SegmentId::from_static(name))
    }

    /// Whether the service belongs to the user rather than to one account
    /// ("Es besteht kein direkter Kontobezug" [Messages C.11.4]; an
    /// exemption order holds for all accounts of the user [Messages C.9.1.2]).
    fn of_the_user(self) -> bool {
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
                | Self::AccessLock
                | Self::PinUnlock
        )
    }

    /// Whether the user parameter data have no say: their operations are
    /// sent wherever the bank offers them, in a dialog of their own that
    /// needs no user parameter data [PINTAN B.4.3.1].
    fn needs_no_permission(self) -> bool {
        matches!(self, Self::AccessLock | Self::PinUnlock)
    }

    /// The transaction the service cannot do without, beside the one that
    /// carries it.
    fn prerequisite(self) -> Option<SegmentId> {
        match self {
            Self::InternalTransfer => Some(SegmentId::from_static("HKCUB")),
            _ => None,
        }
    }
}

/// The document format of account transactions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum StatementFormat {
    /// SWIFT MT940/MT942 (`HKKAZ`).
    Mt940,
    /// ISO 20022 camt.052 (`HKCAZ`).
    Camt,
}

/// Whether a service needs a TAN ("TAN erforderlich" of `HIPINS`, PINTAN
/// B.8.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TanNeed {
    /// Every use needs a TAN or an approval.
    Required,
    /// The bank parameter data exempt the service from a TAN. A bank may
    /// still ask for one (it decides per use, PSD2 exemptions).
    NotRequired,
    /// The parameter data do not say, or the segments of the service say
    /// different things.
    Unknown,
}

/// Whether the user can use a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Availability {
    /// The bank offers it (and, for an account, the UPD permit it).
    Offered {
        /// Whether it needs a TAN.
        tan: TanNeed,
    },
    /// The bank does not offer it, or the UPD rule it out for the account
    /// ("UPD-Verwendung" 0). The library refuses it before sending.
    NotOffered,
    /// The bank offers it, but the UPD do not say whether the account may
    /// use it ("UPD-Verwendung" 1, or an account the UPD do not list): the
    /// library sends it and the bank decides.
    BankDecides,
}

/// The capabilities of an access, read from its parameter data
/// ([`AccessState::capabilities`]).
#[derive(Debug, Clone, Copy)]
pub struct Capabilities<'a> {
    state: &'a AccessState,
}

impl AccessState {
    /// What the bank offers the user, from the parameter data held. Before
    /// the first parameter data every service is
    /// [`Availability::NotOffered`].
    pub fn capabilities(&self) -> Capabilities<'_> {
        Capabilities { state: self }
    }
}

impl<'a> Capabilities<'a> {
    /// The access state the answers come from.
    pub(super) fn state(&self) -> &'a AccessState {
        self.state
    }
}

impl Capabilities<'_> {
    /// Whether `service` can be used, for `account` if given. For a service
    /// of the user ([`Service::TrustedPayees`], [`Service::ExemptionOrders`] and
    /// their siblings, [`Service::AccessLock`], [`Service::PinUnlock`]) the
    /// account makes no difference.
    pub fn service(&self, service: Service, account: Option<&Account>) -> Availability {
        let offered: Vec<SegmentId> = service.segments().filter(|id| self.offers(*id)).collect();
        let prerequisite = service.prerequisite();
        if offered.is_empty() || prerequisite.is_some_and(|segment| !self.offers(segment)) {
            return Availability::NotOffered;
        }
        let tan = self.tan_need(&offered);
        let user = self.state.user().filter(|_| service.of_the_user());
        let permission = |segment| match (user, account) {
            _ if service.needs_no_permission() => Permission::Permitted,
            (Some(user), _) => user.permission(segment),
            (None, Some(account)) if !service.of_the_user() => account.permission(segment),
            _ => Permission::Permitted,
        };
        let permissions = offered.iter().map(|segment| permission(*segment));
        let best = permissions.fold(Permission::NotPermitted, |best, permission| match (best, permission) {
            (Permission::Permitted, _) | (_, Permission::Permitted) => Permission::Permitted,
            (Permission::BankDecides, _) | (_, Permission::BankDecides) => Permission::BankDecides,
            _ => Permission::NotPermitted,
        });
        let best = match (best, prerequisite.map(permission)) {
            (_, Some(Permission::NotPermitted)) => Permission::NotPermitted,
            (Permission::Permitted, Some(Permission::BankDecides)) => Permission::BankDecides,
            (best, _) => best,
        };
        match best {
            Permission::Permitted => Availability::Offered { tan },
            Permission::BankDecides => Availability::BankDecides,
            Permission::NotPermitted => Availability::NotOffered,
        }
    }

    /// Whether the bank offers the Verification of Payee (`HKVPP`, VOP
    /// C.10.7.1.1).
    pub fn payee_verification(&self) -> Availability {
        let segment = SegmentId::from_static("HKVPP");
        match self.offers(segment) {
            true => Availability::Offered { tan: self.tan_need(&[segment]) },
            false => Availability::NotOffered,
        }
    }

    /// Whether the business transaction `segment` (the id of its request
    /// segment, such as `HKWDU`) needs a TAN at this bank, whatever the
    /// user parameter data say about an account: for a transaction no
    /// [`Service`] stands for alone, or one whose
    /// [`Availability::BankDecides`]. [`TanNeed::Unknown`] for a segment the
    /// bank does not list.
    pub fn segment_tan_need(&self, segment: SegmentId) -> TanNeed {
        self.tan_need(&[segment])
    }

    /// When the parameter data were received: what decides whether fresh
    /// ones are due.
    pub fn parameters_age(&self) -> ParametersAge {
        self.state.parameters_age()
    }

    /// Whether the bank offers a version of `segment` that this library
    /// implements: a bank that offers only another version is not shown as
    /// offering the service, which the call would refuse with
    /// `NotOffered`.
    fn offers(&self, segment: SegmentId) -> bool {
        self.state.bank().is_some_and(|bank| {
            bank.catalog().versions(segment).any(|version| crate::v3::segment::registry::is_known(segment, version))
        })
    }

    /// The TAN need the offered segments agree on.
    fn tan_need(&self, segments: &[SegmentId]) -> TanNeed {
        let Some(bank) = self.state.bank() else { return TanNeed::Unknown };
        let mut needs = segments.iter().map(|segment| bank.tan_required(*segment));
        let first = needs.next().flatten();
        match first {
            Some(required) if needs.all(|need| need == Some(required)) => match required {
                true => TanNeed::Required,
                false => TanNeed::NotRequired,
            },
            _ => TanNeed::Unknown,
        }
    }
}
