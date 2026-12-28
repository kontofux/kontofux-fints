//! SEPA direct debits ("SEPA-Lastschriften"): the segments of [Messages
//! C.10.2.5] (Einzellastschriften, CORE), [Messages C.10.2.6]
//! (Firmeneinzellastschriften, B2B), [Messages C.10.3.2] (Sammellastschriften,
//! CORE) and [Messages C.10.3.3] (Firmensammellastschriften, B2B).
//!
//! Every direct debit in FinTS is a dated one ("terminiert"): the
//! submission of an undated debit was deleted from the standard
//! ([Messages C.10.2.5.1], [Messages C.10.2.6.1], [Messages C.10.3.2.1],
//! [Messages C.10.3.3.1] "Gelöscht"); the collection date is
//! `<ReqdColltnDt>` of the pain.008 document. The bank may give each
//! submission an order id ("Auftragsidentifikation"), with which it is
//! listed, changed (single debits only) and cancelled.
//!
//! | Module | Transaction | Segments (versions) | Source |
//! |---|---|---|---|
//! | [`single`] | submit a single debit, CORE / B2B | HKDSE, HIDSE, HIDSES (1, 2); HKBSE, HIBSE, HIBSES (1, 2) | Messages C.10.2.5.4.1, C.10.2.5.4.2, C.10.2.6.2.1, C.10.2.6.2.2 |
//! | [`batch`] | submit a batch, CORE / B2B | HKDME, HIDME, HIDMES (1, 2); HKBME, HIBME, HIBMES (1, 2) | Messages C.10.3.2.2.1, C.10.3.2.2.2, C.10.3.3.2.1, C.10.3.3.2.2 |
//! | [`list`] | list the pending single debits / batches | HKDBS, HIDBS, HIDBSS (1, 2); HKBBS, HIBBS, HIBBSS (1, 2); HKDMB, HIDMB, HIDMBS (1); HKBMB, HIBMB, HIBMBS (1) | Messages C.10.2.5.4.5, C.10.2.5.4.6, C.10.2.6.2.4, C.10.2.6.2.5, C.10.3.2.2.4, C.10.3.3.2.3 |
//! | [`modify`] | change a pending single debit | HKDSA, HIDSA, HIDSAS (1); HKBSA, HIBSA, HIBSAS (1) | Messages C.10.2.5.4.4, C.10.2.6.2.3 |
//! | [`cancel`] | cancel a pending single debit / batch | HKDSL, HIDSLS (1); HKBSL, HIBSLS (1); HKDML, HIDMLS (1); HKBML, HIBMLS (1) | Messages C.10.2.5.4.7, C.10.2.6.2.6, C.10.3.2.2.5, C.10.3.3.2.4 |
//! | [`returned`] | the debtor's side: list the debits that can be returned, return one | HKDSB, HIDSB, HIDSBS (1); HKDSW, HIDSWS (1) | Messages C.10.2.5.2, C.10.2.5.3 |
//! | [`lead`] | the coded lead times of the version 2 parameters | — | Messages D "Minimale Vorlaufzeit SEPA-Lastschrift" and its siblings |
//!
//! Versions: every version of these segments in the 2022 document. Not
//! implemented, and documented as extension points:
//!
//! - the SEPA-COR1 transactions (HKDSC, HKDMC [Messages C.10.2.5.4.3,
//!   C.10.3.2.2.3]): the scheme no longer exists (DFÜ agreement, appendix 3,
//!   2.2.2.5: "Only CORE … and B2B … is permissible"); a bank that still
//!   lists their parameter segments is read as for any unknown segment;
//! - the standing direct debits (HKDDE … HKDDL, [Messages C.10.2.7]): a
//!   further module beside these.
//!
//! The pain.008 document is transparent `bin` data, as the pain.001 of the
//! transfers: its rules (local instrument `CORE` for the HKD… segments,
//! `B2B` for the HKB… ones, the control sum of a batch, the debtor's
//! address outside the EU/EEA) belong to whoever writes it.

pub mod batch;
pub mod cancel;
pub mod lead;
pub mod list;
pub mod modify;
pub mod returned;
pub mod single;

use crate::v3::segment::element::Num;
use crate::v3::segment::field::{Direction, Violation};

/// Declares the family enum of a segment with its implemented versions.
macro_rules! family {
    ($(#[$meta:meta])* $name:ident: $id:literal { $($variant:ident($segment:ty) = $version:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq)]
        #[non_exhaustive]
        pub enum $name {
            $(
                #[doc = concat!("Version ", stringify!($version), ".")]
                $variant($segment),
            )+
        }

        impl crate::v3::segment::Family for $name {
            const ID: crate::types::SegmentId = crate::types::SegmentId::from_static($id);
            const IMPLEMENTED: &'static [u16] = &[$($version),+];
        }
    };
}

/// Declares a parameter segment with its parameter group
/// ([`parameter_segment`](crate::v3::segment::parameters::parameter_segment)).
macro_rules! parameters {
    ($(#[$meta:meta])* $name:ident: $id:literal version $version:literal, $group:ty) => {
        crate::v3::segment::parameters::parameter_segment! {
            $(#[$meta])*
            $name: $id version $version, $group
        }
    };
}

/// Declares the confirmation of a submission (`HIDSE`, `HIDME`, …): the
/// order id, if the bank gives one at once.
macro_rules! confirmation {
    ($(#[$meta:meta])* $name:ident: $id:literal version $version:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version $version, Response {
                /// Auftragsidentifikation (`an ..99`, O): "Falls das
                /// Kreditinstitut schon bei der Einreichung eine
                /// Auftragsidentifikation zurückmelden kann, sollte diese
                /// Möglichkeit genutzt werden"; otherwise the client lists
                /// the pending debits to learn it.
                order_id: Option<crate::v3::segment::business::OrderId> [O],
            }
        }
    };
}

pub(crate) use {confirmation, family, parameters};

crate::group! {
    /// The lead times of version 1 of the submission and change parameters
    /// [Messages D "Parameter terminierte SEPA-Einzellastschrift einreichen"
    /// (and "… ändern", "… Firmeneinzellastschrift …"), version 1], in
    /// business days ("Bankarbeitstage") for the minima and calendar days
    /// for the maxima: one pair for the sequence types FNAL and RCUR, one for
    /// FRST and OOFF.
    ///
    /// Wire form: `2:90:5:90`. "Die maximale Vorlaufzeit muss größer oder
    /// gleich der minimalen Vorlaufzeit sein" [Messages D "Maximale
    /// Vorlaufzeit FNAL/RCUR"]: the codec refuses to write a group that
    /// breaks it.
    #[derive(Clone, PartialEq, Eq)]
    pub struct SequenceLeadTimes, check = sequence_lead_times {
        /// Minimale Vorlaufzeit FNAL/RCUR (`num ..4`, M, `>= 1`).
        min_recurring: Num<4> [M range(1..=9999)],
        /// Maximale Vorlaufzeit FNAL/RCUR (`num ..4`, M).
        max_recurring: Num<4> [M],
        /// Minimale Vorlaufzeit FRST/OOFF (`num ..4`, M, `>= 1`).
        min_first: Num<4> [M range(1..=9999)],
        /// Maximale Vorlaufzeit FRST/OOFF (`num ..4`, M).
        max_first: Num<4> [M],
    }
}

/// The maximum is at least the minimum [Messages D "Maximale Vorlaufzeit
/// FNAL/RCUR", "… FRST/OOFF"].
fn sequence_lead_times(times: &SequenceLeadTimes, _: Direction) -> Result<(), Violation> {
    if times.max_recurring < times.min_recurring || times.max_first < times.min_first {
        return Err(Violation::invalid("max_recurring"));
    }
    Ok(())
}
