//! Anzeige der verfügbaren TAN-Medien, `HKTAB` 5 (PINTAN C.3.1.1) and 4
//! (PINTAN E.2.1.4).

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::pintan::{
    HitabV4, HitabV5, HitabsV4, HitabsV5, TanMedium, TanMediumClass, TanMediumStatus, TanMediumV4, TanUsageOption,
};
use kontofux_fints::v3::wire::RawSegment;

use super::common::{Head, head};
use super::{Cx, Handler};
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::transaction::Transaction;

pub(crate) struct TanMedia;

impl Handler for TanMedia {
    fn transaction(&self) -> Transaction {
        Transaction::TanMedia
    }

    /// `HITABS` 5, or 4 ([`Scenario::segment_versions`]) (PINTAN C.3.1.1 c,
    /// E.2.1.4 c).
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let at = Some(reference);
        let versions = scenario.versions_of(Transaction::TanMedia, &[4, 5]);
        Ok(versions
            .into_iter()
            .map(|version| match version {
                4 => deferred(HitabsV4 { max_orders, min_signatures, security_class }, at),
                _ => deferred(HitabsV5 { max_orders, min_signatures, security_class }, at),
            })
            .collect())
    }

    /// `HITAB` in the version of the request with every medium the user has
    /// now: the scenario's, as registered and removed since (PINTAN C.3.1.1
    /// b, E.2.1.4 b).
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let media = cx
            .services
            .media
            .iter()
            .map(|medium| TanMedium {
                class: TanMediumClass::Mobile,
                status: if medium.active { TanMediumStatus::Active } else { TanMediumStatus::Available },
                security_function: None,
                card_number: None,
                card_sequence: None,
                card_kind: None,
                account: None,
                valid_from: None,
                valid_until: None,
                list_number: None,
                name: Some(medium.name.clone()),
                phone_masked: None,
                phone: None,
                sms_account: None,
                free_tans: None,
                last_used: None,
                activated_on: None,
            })
            .collect::<Vec<_>>();
        cx.answer.segment(cx.reference, 20, "Auftrag ausgeführt.");
        let (usage, at) = (TanUsageOption::AllActive, Some(cx.reference));
        cx.answer.data(match request.head().version {
            4 => deferred(HitabV4 { usage, media: media.into_iter().map(older).collect() }, at),
            _ => deferred(HitabV5 { usage, media }, at),
        });
        Ok(())
    }
}

/// A medium as TAN-Medium-Liste version 4 lists it: without "Sicherheits-
/// funktion, kodiert".
fn older(medium: TanMedium) -> TanMediumV4 {
    TanMediumV4 {
        class: medium.class,
        status: medium.status,
        card_number: medium.card_number,
        card_sequence: medium.card_sequence,
        card_kind: medium.card_kind,
        account: medium.account,
        valid_from: medium.valid_from,
        valid_until: medium.valid_until,
        list_number: medium.list_number,
        name: medium.name,
        phone_masked: medium.phone_masked,
        phone: medium.phone,
        sms_account: medium.sms_account,
        free_tans: medium.free_tans,
        last_used: medium.last_used,
        activated_on: medium.activated_on,
    }
}
