//! What the bank, its parameters or this library do not offer for a call.

use std::fmt;

use crate::security::SecurityMethod;
use crate::types::{Protocol, SegmentId};

/// What exactly cannot be done.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum NotOffered {
    /// The bank's parameter data does not offer the business transaction, or
    /// no version of it that this library implements.
    Transaction {
        /// The request segment of the transaction.
        segment: SegmentId,
    },
    /// The user parameter data does not permit the transaction for the
    /// account.
    NotPermitted {
        /// The request segment of the transaction.
        segment: SegmentId,
    },
    /// The bank offers the transaction, but its parameters (BPD) do not
    /// allow this use of it: an element the parameters rule out ("N: sonst"),
    /// for example a dated change of a standing order where "Terminierte
    /// Änderung erlaubt" is `N`, or the conversion of an instant payment the
    /// bank does not accept. Nothing was sent.
    NotAllowed {
        /// The request segment of the transaction.
        segment: SegmentId,
        /// What the parameters do not allow, in a few words.
        what: &'static str,
    },
    /// The bank and this library have no protocol version in common, or the
    /// pinned one is not available.
    Protocol(Protocol),
    /// The bank demands strong customer authentication for the
    /// initialisation of the dialog of its own that a PIN/TAN management
    /// transaction runs in [PINTAN B.4.3.1] (`Access::manage`): it does not
    /// admit the transaction without one. The dialog was ended and the
    /// transaction not sent; run it in the ordinary dialog (`open`, which
    /// answers the login's challenge, then `execute`). Or a request that
    /// must not need the user would need `HKTAN`
    /// ([`PendingTransactions::without_tan`](crate::op::PendingTransactions::without_tan)
    /// and the switch of the same name of other requests):
    /// nothing was sent; without that restriction the bank may ask for a
    /// TAN.
    AuthenticationRequired {
        /// The request segment of the transaction.
        segment: SegmentId,
    },
    /// The bank does not admit an anonymous dialog
    /// ([`Quirk::NoAnonymousDialog`](crate::compat::Quirk::NoAnonymousDialog)):
    /// nothing was sent. Synchronise instead; that brings the bank parameter
    /// data too.
    AnonymousDialog,
    /// The credentials are of another security procedure than the call
    /// needs: the transactions of the PIN/TAN procedure (PIN change, lock and
    /// unlock, TAN media and generators, [PINTAN C.1–C.3]) need PIN
    /// credentials, and a dialog keeps the procedure of its initialisation
    /// to its end, its end included [PINTAN B.1; HBCI B.1.1]. Nothing was
    /// sent; the dialog, if any, is handed back unchanged.
    WrongCredentials {
        /// The procedure the call needs.
        required: SecurityMethod,
        /// The procedure of the credentials given.
        given: SecurityMethod,
    },
}

impl fmt::Display for NotOffered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transaction { segment } => write!(f, "the bank does not offer {segment}"),
            Self::NotPermitted { segment } => write!(f, "{segment} is not permitted for this account"),
            Self::NotAllowed { segment, what } => write!(f, "the bank's parameters for {segment} do not allow {what}"),
            Self::Protocol(protocol) => write!(f, "protocol version {} is not available", protocol.hbci_version()),
            Self::AuthenticationRequired { segment } => {
                write!(f, "the bank admits {segment} only after strong customer authentication")
            }
            Self::AnonymousDialog => f.write_str("the bank does not admit an anonymous dialog"),
            Self::WrongCredentials { required, given } => {
                write!(
                    f,
                    "{} credentials were given where {} credentials are needed",
                    method(*given),
                    method(*required)
                )
            }
        }
    }
}

/// The name of a security procedure in an error message.
fn method(method: SecurityMethod) -> &'static str {
    match method {
        SecurityMethod::Pin => "PIN/TAN",
        SecurityMethod::Rah => "key",
    }
}
