//! Any request segment, through the full dialog, security and
//! authentication machinery (docs/ARCHITECTURE.md §9.1).

use std::fmt;

use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::sealed;
use crate::types::{OrderRef, SegmentId};
use crate::v3::segment::Segment;
use crate::v3::wire::SegmentBuf;

/// **Unstable:** not covered by semver (docs/API.md §2); feature `unstable-protocol`.
///
/// Sends one request segment of any kind, also one defined outside this
/// crate, through the full dialog, security and authentication machinery.
///
/// This is how a transaction can be used before the library has a typed
/// operation for it. The caller is responsible for choosing a segment
/// version the bank offers ([`crate::v3::segment::Catalog`]) and for its
/// content; the engine checks neither, and the bank decides.
///
/// The engine adds what every request gets: `HKTAN` where the bank's
/// PIN/TAN parameters demand strong customer authentication for the
/// segment [PINTAN B.4], and the Verification of Payee where the bank lists
/// the segment for it [VOP C.10.7].
///
/// **Always treated as an order.** The engine cannot know whether an
/// unknown segment executes anything, so it assumes it may: the request
/// carries an [`OrderIntent`](crate::dialog::OrderIntent), is recorded
/// ahead of sending by a driver with a store, and an answer that is lost
/// or cannot be read leaves it in doubt ([`Error::InDoubt`]) instead
/// of being retried. So is a request for a list that the bank answers only
/// with 3010 ("no entries"): for an order it would mean that nothing was done.
///
/// A persisted challenge of a custom request records the request segment's
/// identifier and version, so it loads only as the challenge of a
/// `Custom` with the same segment type ([`crate::sca::Challenge::from_bytes`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Custom<Req> {
    request: Req,
    reference: Option<OrderRef>,
}

impl<Req: Segment> Custom<Req> {
    /// Wraps a request segment.
    pub fn new(request: Req) -> Self {
        Self { request, reference: None }
    }

    /// Gives the request the application's own reference ([`OrderRef`]),
    /// as for the typed orders: for a segment that submits an order.
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The request segment.
    pub fn request(&self) -> &Req {
        &self.request
    }
}

impl<Req> sealed::Sealed for Custom<Req> {}

impl<Req: Segment + Clone + fmt::Debug + Send + Sync + 'static> Operation for Custom<Req> {
    type Output = RawReply;
    const KIND: OperationKind = OperationKind::Custom;
    const SEGMENT: Option<(SegmentId, u16)> = Some((Req::ID, Req::VERSION));

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// The request segment as given; a strong customer authentication
    /// refers to it.
    fn plan(&self, _cx: &PlanCx<'_>) -> Result<Plan, Error> {
        Ok(Plan::new(Req::ID).segment(self.request.clone()))
    }

    /// Every response segment that refers to the request (Formals B.7.5.2,
    /// "Bezugssegment"), as received.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<RawReply, Error> {
        Ok(RawReply { segments: answer.raw_responses() })
    }
}

/// **Unstable:** not covered by semver (docs/API.md §2); feature `unstable-protocol`.
///
/// The bank's answer to a [`Custom`] operation: every response segment that
/// refers to the request, exactly as received. The return codes (`HIRMS`)
/// are in the [`Reply`](crate::feedback::Reply) around it, and `HITAN`,
/// which the engine reads, is left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawReply {
    segments: Vec<SegmentBuf>,
}

impl RawReply {
    /// The response segments in message order.
    pub fn segments(&self) -> &[SegmentBuf] {
        &self.segments
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialog::Dialog;
    use crate::sca::{AnyChallenge, Challenge};
    use crate::setup::{Product, Setup};
    use crate::state::StateError;
    use crate::types::{BankCode, DialogId, ProductId, UserId};
    use crate::v3::segment::business::balance::{HksalV7, HksalV8};

    type CustomV7 = Custom<HksalV7>;
    type CustomV8 = Custom<HksalV8>;

    fn challenge() -> Challenge<CustomV7> {
        let setup = Setup::builder(BankCode::germany("10010010").unwrap(), UserId::new("user").unwrap())
            .product(Product::new(ProductId::new("TEST").unwrap(), "1").unwrap())
            .build()
            .unwrap();
        Challenge::tan_for_test(Dialog::for_test(&setup, DialogId::new("D1").unwrap()))
    }

    #[test]
    fn a_custom_challenge_loads_only_for_its_request_segment_and_version() {
        let bytes = challenge().to_bytes();
        assert_eq!(Challenge::<CustomV7>::from_bytes(&bytes).unwrap().to_bytes(), bytes);
        assert_eq!(Challenge::<CustomV8>::from_bytes(&bytes).unwrap_err(), StateError::WrongKind);
        let any = AnyChallenge::from_bytes(&bytes).unwrap();
        assert_eq!(any.kind(), OperationKind::Custom);
        let any = any.downcast::<CustomV8>().unwrap_err();
        assert!(any.downcast::<CustomV7>().is_ok());
    }

    #[test]
    fn a_custom_challenge_without_its_request_segment_is_corrupt() {
        let mut without = challenge();
        without.suspended_mut().segment = None;
        assert_eq!(Challenge::<CustomV7>::from_bytes(&without.to_bytes()).unwrap_err(), StateError::Corrupt);
    }
}
