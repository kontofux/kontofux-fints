//! Which SEPA schemas (pain.001, pain.008) an order accepts: a transaction
//! whose parameters list "Unterstützte SEPA-Datenformate" (`HIIPZS`,
//! `HIIPMS`, `HICUMS`, `HIDSES`, `HIBSES`, `HIDMES`, `HIBMES` from the versions that
//! carry the element) accepts those; every other order the ones of
//! `HISPAS` [Messages D "Unterstützte SEPA-Datenformate"].

use super::AccessState;
use crate::compat::Profile;
use crate::payload::DebitScheme;
use crate::types::SepaDescriptor;
use crate::v3::segment::Catalog;
use crate::v3::segment::business::debit::batch::{HibmesV2, HidmesV2, Hkbme, Hkdme};
use crate::v3::segment::business::debit::single::{HibsesV2, HidsesV2, Hkbse, Hkdse};
use crate::v3::segment::business::instant::{HiipmsV1, HiipmsV2, HiipzsV1, HiipzsV2, Hkipm, Hkipz};
use crate::v3::segment::business::internal::{HicumsV1, Hkcum};

/// A SEPA order, as far as the schemas it accepts differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SepaOrder {
    /// A credit transfer, scheduled or not, single or as a batch, or a
    /// standing order: the pain.001 schemas of `HISPAS`.
    Transfer,
    /// An instant payment (`HKIPZ`).
    InstantTransfer,
    /// A batch of instant payments (`HKIPM`).
    InstantBatch,
    /// A transfer to one of the accounts the bank keeps as recipients
    /// (`HKCUM`).
    InternalTransfer,
    /// A single direct debit of the scheme (`HKDSE`, `HKBSE`).
    DirectDebit(DebitScheme),
    /// A batch of direct debits of the scheme (`HKDME`, `HKBME`).
    DebitBatch(DebitScheme),
}

impl SepaOrder {
    /// "pain.001" or "pain.008".
    fn message(self) -> &'static str {
        match self {
            Self::Transfer | Self::InstantTransfer | Self::InstantBatch | Self::InternalTransfer => "pain.001",
            Self::DirectDebit(_) | Self::DebitBatch(_) => "pain.008",
        }
    }

    /// The version of the order's segment the operation would send.
    fn version(self, catalog: &Catalog, profile: &Profile) -> Option<u16> {
        match self {
            Self::Transfer => None,
            Self::InstantTransfer => catalog.best::<Hkipz>(profile),
            Self::InstantBatch => catalog.best::<Hkipm>(profile),
            Self::InternalTransfer => catalog.best::<Hkcum>(profile),
            Self::DirectDebit(DebitScheme::Core) => catalog.best::<Hkdse>(profile),
            Self::DirectDebit(DebitScheme::B2b) => catalog.best::<Hkbse>(profile),
            Self::DebitBatch(DebitScheme::Core) => catalog.best::<Hkdme>(profile),
            Self::DebitBatch(DebitScheme::B2b) => catalog.best::<Hkbme>(profile),
        }
    }

    /// The schemas the parameters of `version` list themselves; empty
    /// where the version has no such element or the bank lists none.
    fn own(self, catalog: &Catalog, version: u16) -> Vec<SepaDescriptor> {
        let formats = match (self, version) {
            (Self::InstantTransfer, 1) => parameters::<HiipzsV1>(catalog).map(|p| p.parameters.formats),
            (Self::InstantTransfer, _) => parameters::<HiipzsV2>(catalog).map(|p| p.parameters.formats),
            (Self::InstantBatch, 1) => parameters::<HiipmsV1>(catalog).map(|p| p.parameters.formats),
            (Self::InstantBatch, _) => parameters::<HiipmsV2>(catalog).map(|p| p.parameters.formats),
            (Self::InternalTransfer, _) => parameters::<HicumsV1>(catalog).map(|p| p.parameters.formats),
            (Self::DirectDebit(_) | Self::DebitBatch(_), 1) | (Self::Transfer, _) => None,
            (Self::DirectDebit(DebitScheme::Core), _) => parameters::<HidsesV2>(catalog).map(|p| p.parameters.formats),
            (Self::DirectDebit(DebitScheme::B2b), _) => parameters::<HibsesV2>(catalog).map(|p| p.parameters.formats),
            (Self::DebitBatch(DebitScheme::Core), _) => parameters::<HidmesV2>(catalog).map(|p| p.parameters.formats),
            (Self::DebitBatch(DebitScheme::B2b), _) => parameters::<HibmesV2>(catalog).map(|p| p.parameters.formats),
        };
        formats.unwrap_or_default()
    }
}

fn parameters<P: crate::v3::segment::Segment>(catalog: &Catalog) -> Option<P> {
    catalog.parameters::<P>().ok().flatten()
}

/// The schemas `order` accepts when sent in `version` of its segment, in
/// the bank's spelling and order: its own list where the parameters have
/// one, otherwise `HISPAS`; only schemas of the order's message.
pub(crate) fn accepted(state: &AccessState, order: SepaOrder, version: Option<u16>) -> Vec<SepaDescriptor> {
    let Some(bank) = state.bank() else { return Vec::new() };
    let own = version.map(|version| order.own(bank.catalog(), version)).unwrap_or_default();
    let listed = if own.is_empty() { bank.sepa_descriptors().to_vec() } else { own };
    listed.into_iter().filter(|descriptor| descriptor.as_str().contains(order.message())).collect()
}

/// As [`accepted`], for the version the operation would send.
pub(crate) fn offered(state: &AccessState, order: SepaOrder) -> Vec<SepaDescriptor> {
    let version = state.bank().and_then(|bank| order.version(bank.catalog(), &Profile::default()));
    accepted(state, order, version)
}
