//! The user parameter data (UPD, Formals E) as the application sees them,
//! built from the segments the bank sent (`HIUPA`, `HIUPD`), which are kept
//! as received and are the persisted form.

use std::fmt;

use crate::compat::{Deviation, DeviationKind, Location};
use crate::types::{AccountRef, Currency, Iban, SegmentId};
use crate::v3::segment::parameters::UpdUsage;
use crate::v3::segment::{DecodeCx, HiupaV4, HiupdV6, Segment, SegmentError, codec};
use crate::v3::wire::SegmentBuf;

use super::AccountLimit;
use super::bank::bank_code;

/// Whether `id` belongs to the user parameter data (Formals E.2, E.3).
pub(crate) fn is_upd_segment(id: SegmentId) -> bool {
    id == HiupaV4::ID || id == HiupdV6::ID
}

/// An account as the bank describes it in the user parameter data (`HIUPD`)
/// or the SEPA account list (`HISPA`).
///
/// Personal data: `Debug` shows the redacted account reference only.
#[derive(Clone, PartialEq, Eq)]
pub struct Account {
    pub(crate) reference: AccountRef,
    pub(crate) holder: String,
    pub(crate) product_name: Option<String>,
    pub(crate) currency: Option<Currency>,
    pub(crate) permitted: Vec<SegmentId>,
    /// "UPD-Verwendung" 0: what the list leaves out is not allowed
    /// (Formals E.2).
    pub(crate) complete_list: bool,
    pub(crate) limit: Option<AccountLimit>,
    pub(crate) transaction_limits: Vec<(SegmentId, AccountLimit)>,
}

/// What the user parameter data say about one business transaction for one
/// account (Formals E.2 "UPD-Verwendung", E.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Permission {
    /// The UPD list the transaction for the account.
    Permitted,
    /// The UPD do not list it and say that what they leave out is not
    /// allowed ("UPD-Verwendung" 0). The library refuses it before sending.
    NotPermitted,
    /// The UPD say nothing about it: they do not list it but leave unlisted
    /// transactions to the bank ("UPD-Verwendung" 1: "Diese Prüfung kann
    /// nur online vom Kreditinstitutssystem vorgenommen werden"), or they do
    /// not list the account. The library sends it and the bank decides.
    BankDecides,
}

impl Account {
    /// How the protocol addresses the account.
    pub fn reference(&self) -> &AccountRef {
        &self.reference
    }

    /// The account holder's name.
    pub fn holder(&self) -> &str {
        &self.holder
    }

    /// The bank's product name for the account ("Kontoproduktbezeichnung").
    pub fn product_name(&self) -> Option<&str> {
        self.product_name.as_deref()
    }

    /// The account currency.
    pub fn currency(&self) -> Option<Currency> {
        self.currency
    }

    /// The limit for debits from the account ("Kontolimit"), if the bank
    /// states one. It states either this or limits per transaction
    /// ([`Self::transaction_limit`]).
    pub fn limit(&self) -> Option<AccountLimit> {
        self.limit
    }

    /// The limit for the business transaction `segment` on this account, if
    /// the bank states one ("geschäftsvorfallbezogenes Limit", Formals E.3).
    pub fn transaction_limit(&self, segment: SegmentId) -> Option<AccountLimit> {
        self.transaction_limits.iter().find(|(limited, _)| *limited == segment).map(|(_, limit)| *limit)
    }

    /// Whether the user parameter data list the business transaction
    /// `segment` for this account. With "UPD-Verwendung" 1 a transaction
    /// they do not list may still be allowed: see [`Self::permission`].
    pub fn permits(&self, segment: SegmentId) -> bool {
        self.permitted.contains(&segment)
    }

    /// What the user parameter data say about `segment` for this account,
    /// taking "UPD-Verwendung" into account (Formals E.2).
    pub fn permission(&self, segment: SegmentId) -> Permission {
        match (self.permits(segment), self.complete_list) {
            (true, _) => Permission::Permitted,
            (false, true) => Permission::NotPermitted,
            (false, false) => Permission::BankDecides,
        }
    }

    /// The account of one `HIUPD`, if it names one the library can address.
    fn from_hiupd(hiupd: &HiupdV6) -> Option<Self> {
        let iban = hiupd.iban.as_ref().and_then(|iban| Iban::parse(iban.as_str()).ok());
        let national = hiupd.account.as_ref().and_then(|ktv| {
            let subaccount = ktv.subaccount.as_ref().map(|subaccount| subaccount.as_str());
            Some((ktv.number.as_str(), subaccount, bank_code(&ktv.bank)?))
        });
        let reference = match (iban, national) {
            (Some(iban), Some((number, subaccount, bank))) => {
                AccountRef::sepa(iban.clone(), None).with_national(number, subaccount, bank).unwrap_or_else(|_| {
                    // A national form that does not validate is dropped; the
                    // IBAN alone addresses the account.
                    AccountRef::sepa(iban, None)
                })
            }
            (Some(iban), None) => AccountRef::sepa(iban, None),
            (None, Some((number, subaccount, bank))) => AccountRef::national(number, subaccount, bank).ok()?,
            (None, None) => return None,
        };
        Some(Self {
            reference,
            holder: hiupd.holder.as_str().to_owned(),
            product_name: hiupd.product_name.as_ref().map(|name| name.as_str().to_owned()),
            currency: hiupd.currency,
            permitted: hiupd.transactions.iter().map(|transaction| transaction.segment).collect(),
            complete_list: true,
            limit: hiupd.limit.as_ref().map(AccountLimit::of_account),
            transaction_limits: hiupd
                .transactions
                .iter()
                .filter_map(|transaction| Some((transaction.segment, AccountLimit::of_transaction(transaction)?)))
                .collect(),
        })
    }
}

impl From<&Account> for AccountRef {
    fn from(account: &Account) -> Self {
        account.reference.clone()
    }
}

impl fmt::Debug for Account {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Account").field("reference", &self.reference).finish_non_exhaustive()
    }
}

/// The user parameter data (UPD, Formals E): what one user may do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserParameters {
    version: u16,
    usage: UpdUsage,
    accounts: Vec<Account>,
    /// The transactions any `HIUPD` lists, also one without an account:
    /// "nicht kontobezogene Geschäftsvorfälle" (Formals E.3).
    permitted: Vec<SegmentId>,
    segments: Vec<SegmentBuf>,
}

impl UserParameters {
    /// The UPD version. Version 0 means that the UPD are valid for the
    /// dialog they came in only, and the next initialisation asks for them
    /// again (Formals E.2 "UPD-Version").
    pub fn version(&self) -> u16 {
        self.version
    }

    /// Whether transactions the UPD do not list for an account are not
    /// allowed ("UPD-Verwendung" 0), rather than left to the bank (1).
    pub fn lists_all_permitted(&self) -> bool {
        self.usage == UpdUsage::ListedOnly
    }

    /// The accounts the user may access, with their permissions.
    pub fn accounts(&self) -> &[Account] {
        &self.accounts
    }

    /// What the user parameter data say about `segment` for the user,
    /// whatever the account: for a transaction that belongs to no account
    /// ("nicht kontobezogene Geschäftsvorfälle", Formals E.3), such as the
    /// trusted payees. [`Permission::Permitted`] if they list it for any
    /// account or without one.
    pub fn permission(&self, segment: SegmentId) -> Permission {
        match (self.permitted.contains(&segment), self.lists_all_permitted()) {
            (true, _) => Permission::Permitted,
            (false, true) => Permission::NotPermitted,
            (false, false) => Permission::BankDecides,
        }
    }

    /// The segments exactly as the bank sent them.
    pub(crate) fn segments(&self) -> &[SegmentBuf] {
        &self.segments
    }

    /// Builds the user parameter data from the UPD segments of one answer
    /// or of a persisted state. `HIUPA` is required; an `HIUPD` that cannot
    /// be read is kept and reported as
    /// [`DeviationKind::UndecodableSegment`].
    pub(crate) fn from_segments(segments: Vec<SegmentBuf>, cx: &mut DecodeCx<'_>) -> Result<Self, SegmentError> {
        let hiupa = segments
            .iter()
            .find(|segment| segment.head().id == HiupaV4::ID && segment.head().version == HiupaV4::VERSION)
            .ok_or(SegmentError::missing("HIUPA"))?;
        let hiupa = codec::from_bytes::<HiupaV4>(hiupa.as_bytes(), cx)?.segment;
        let mut accounts = Vec::new();
        let mut permitted: Vec<SegmentId> = Vec::new();
        for segment in segments.iter().filter(|segment| segment.head().id == HiupdV6::ID) {
            match decode_hiupd(segment, cx) {
                Ok(hiupd) => {
                    permitted.extend(hiupd.transactions.iter().map(|transaction| transaction.segment));
                    accounts.extend(
                        Account::from_hiupd(&hiupd)
                            .map(|account| Account { complete_list: hiupa.usage == UpdUsage::ListedOnly, ..account }),
                    );
                }
                Err(error) => {
                    let head = segment.head();
                    let location = Location { segment: Some(head.id), number: Some(head.number), element: None };
                    cx.deviation(Deviation::new(DeviationKind::UndecodableSegment, location)).map_err(|_| error)?;
                }
            }
        }
        let version = u16::try_from(hiupa.upd_version.get()).unwrap_or(u16::MAX);
        permitted.sort_unstable();
        permitted.dedup();
        Ok(Self { version, usage: hiupa.usage, accounts, permitted, segments })
    }
}

fn decode_hiupd(segment: &SegmentBuf, cx: &mut DecodeCx<'_>) -> Result<HiupdV6, SegmentError> {
    if segment.head().version != HiupdV6::VERSION {
        return Err(SegmentError::WrongSegment);
    }
    Ok(codec::from_bytes::<HiupdV6>(segment.as_bytes(), cx)?.segment)
}
