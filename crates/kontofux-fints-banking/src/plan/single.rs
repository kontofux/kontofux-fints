//! The plan of a call that is one request and one answer: the protocol
//! library's result is the facade's.

use std::marker::PhantomData;

use kontofux_fints::feedback::Reply;

use super::{Request, Steps, Turn};
use crate::error::Error;

/// One request, one answer.
pub(crate) struct Single<O>(PhantomData<fn() -> O>);

impl<O> Single<O> {
    pub(crate) fn new() -> Self {
        Self(PhantomData)
    }
}

impl<O: Request<Value = <O as kontofux_fints::op::Operation>::Output>> Steps<O> for Single<O> {
    fn answer(&mut self, reply: Reply<O::Output>) -> Result<Turn<O>, Error> {
        Ok(Turn::Done(reply))
    }
}

/// Declares operations whose facade value is their own output, with the
/// [`Single`] plan, also after a restart.
macro_rules! single {
    ($($op:ty),+ $(,)?) => {
        $(
            impl $crate::plan::sealed::Sealed for $op {
                fn alone() -> Option<$crate::plan::Plan<Self>> {
                    Some(Box::new($crate::plan::Single::new()))
                }
            }

            impl $crate::plan::Request for $op {
                type Value = <$op as kontofux_fints::op::Operation>::Output;
            }
        )+
    };
}

single!(
    kontofux_fints::op::Balance,
    kontofux_fints::op::InstantStatus,
    kontofux_fints::op::Synchronize,
    kontofux_fints::op::TanMedia,
    kontofux_fints::op::CreditTransfer,
    kontofux_fints::op::ScheduledTransfer,
    kontofux_fints::op::BatchTransfer,
    kontofux_fints::op::ModifyScheduledTransfer,
    kontofux_fints::op::DeleteScheduledTransfer,
    kontofux_fints::op::CreateStandingOrder,
    kontofux_fints::op::ModifyStandingOrder,
    kontofux_fints::op::SuspendStandingOrder,
    kontofux_fints::op::DeleteStandingOrder,
    kontofux_fints::op::DirectDebit,
    kontofux_fints::op::BatchDirectDebit,
    kontofux_fints::op::CancelDirectDebit,
    kontofux_fints::op::CancelDebitBatch,
    kontofux_fints::op::ReturnDirectDebit,
    kontofux_fints::op::AddTrustedPayee,
    kontofux_fints::op::CreateExemptionOrder,
    kontofux_fints::op::LockPin,
    kontofux_fints::op::UnlockPin,
);
