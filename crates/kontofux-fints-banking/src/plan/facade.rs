//! What a `Bank` keeps besides its access: the clock it shares with the
//! access, the bounds of the readers, the call a challenge suspended, and
//! the count of exchanges that ties fetched documents to their
//! acknowledgement.

use std::any::Any;
use std::sync::Arc;

use kontofux_fints::client::DialogState;
use kontofux_fints::env::{Clock, SystemClock};
use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{ExemptionOrder, TrustedPayee};
use kontofux_fints::sca::Step;
use kontofux_fints::state::AccessState;
use kontofux_fints::types::Timestamp;
use kontofux_fints_formats::Limits;

use super::{Need, Plan, Request};
use crate::entries::Entries;
use crate::error::Error;
use crate::internal::Recipients;

/// One clock for the access and the facade: the access dates its messages,
/// the facade its documents and checks execution dates.
#[derive(Clone)]
pub(crate) struct SharedClock(Arc<dyn Clock + Send + Sync>);

impl SharedClock {
    pub(crate) fn new(clock: impl Clock + Send + Sync + 'static) -> Self {
        Self(Arc::new(clock))
    }
}

impl Default for SharedClock {
    fn default() -> Self {
        Self::new(SystemClock)
    }
}

impl Clock for SharedClock {
    fn now(&self) -> Timestamp {
        self.0.now()
    }
}

/// The call a challenge suspended.
enum Suspended {
    /// A facade call: its plan, as `Plan<O>`.
    Call(Box<dyn Any + Send>),
    /// An operation of `execute`.
    Raw,
}

/// The state of a `Bank` beside its access.
pub struct Facade {
    pub(crate) clock: SharedClock,
    pub(crate) limits: Limits,
    /// The recipient accounts the bank listed in the open dialog.
    pub(crate) recipients: Recipients,
    /// The trusted payees the bank listed in the open dialog.
    pub(crate) trusted: Entries<TrustedPayee>,
    /// The exemption orders the bank listed in the open dialog.
    pub(crate) exemptions: Entries<ExemptionOrder>,
    suspended: Option<Suspended>,
    exchanges: u64,
    saved: Option<u64>,
}

impl Facade {
    pub(crate) fn new(clock: SharedClock, limits: Limits) -> Self {
        Self {
            clock,
            limits,
            recipients: Recipients::default(),
            trusted: Entries::default(),
            exemptions: Entries::default(),
            suspended: None,
            exchanges: 0,
            saved: None,
        }
    }

    /// Admits a new call in the dialog state `dialog`: nothing while a
    /// challenge waits, and the dialog the call needs.
    ///
    /// # Errors
    ///
    /// [`Error::Busy`] while a challenge waits or where the call needs a
    /// dialog of its own but one is open; [`Error::NotLoggedIn`] where it
    /// needs the open dialog.
    pub(crate) fn admit(&mut self, dialog: DialogState, need: Need) -> Result<(), Error> {
        self.tidy(dialog);
        if dialog == DialogState::Suspended || self.suspended.is_some() {
            return Err(Error::Busy);
        }
        match (need, dialog) {
            (Need::Open, DialogState::Open) | (Need::Closed, DialogState::Closed) | (Need::Any, _) => Ok(()),
            (Need::Open, _) => Err(Error::NotLoggedIn),
            (Need::Closed, _) => Err(Error::Busy),
        }
    }

    /// Forgets a suspended call whose challenge was dropped (the access
    /// closed its dialog then), and with a closed dialog what was read in
    /// it.
    fn tidy(&mut self, dialog: DialogState) {
        if dialog == DialogState::Closed {
            self.recipients.clear();
            self.trusted.clear();
            self.exemptions.clear();
        }
        if dialog != DialogState::Suspended {
            self.suspended = None;
        }
    }

    /// Keeps the plan of a call that handed out a challenge.
    pub(crate) fn suspend<O: Request>(&mut self, plan: Plan<O>) {
        self.suspended = Some(Suspended::Call(Box::new(plan)));
    }

    /// The plan that continues a challenge of `O`: the suspended call's, or
    /// after a restart a new one where the call gathered nothing.
    ///
    /// # Errors
    ///
    /// [`Error::Busy`], nothing sent, when the suspended call is another
    /// one (a challenge of `execute` goes to `resume_execute`), or when a
    /// call gathered what a new process no longer has.
    pub(crate) fn suspended_plan<O: Request>(&mut self, dialog: DialogState) -> Result<Plan<O>, Error> {
        self.tidy(dialog);
        match self.suspended.take() {
            Some(Suspended::Call(plan)) => plan.downcast::<Plan<O>>().map(|plan| *plan).map_err(|plan| {
                self.suspended = Some(Suspended::Call(plan));
                Error::Busy
            }),
            Some(Suspended::Raw) => {
                self.suspended = Some(Suspended::Raw);
                Err(Error::Busy)
            }
            None => O::alone().ok_or(Error::Busy),
        }
    }

    /// Admits the continuation of a challenge of `execute`.
    ///
    /// # Errors
    ///
    /// [`Error::Busy`], nothing sent, while a facade call is suspended.
    pub(crate) fn resume_raw(&mut self, dialog: DialogState) -> Result<(), Error> {
        self.tidy(dialog);
        match self.suspended.take() {
            Some(Suspended::Call(plan)) => {
                self.suspended = Some(Suspended::Call(plan));
                Err(Error::Busy)
            }
            Some(Suspended::Raw) | None => Ok(()),
        }
    }

    /// The result of `execute` or `resume_execute`, with its challenge
    /// noted as one of them.
    pub(crate) fn raw<V, O: kontofux_fints::op::Operation>(
        &mut self,
        result: Result<Step<Reply<V>, O>, kontofux_fints::Error>,
    ) -> Result<Step<Reply<V>, O>, Error> {
        self.exchanged();
        if let Ok(Step::Challenge(_)) = &result {
            self.suspended = Some(Suspended::Raw);
        }
        result.map_err(Error::from)
    }

    /// Counts a call on the access.
    pub(crate) fn exchanged(&mut self) {
        self.exchanges = self.exchanges.wrapping_add(1);
    }

    /// How many calls on the access were made: what fetched documents are
    /// tied to.
    pub(crate) fn exchanges(&self) -> u64 {
        self.exchanges
    }

    /// Whether `state` changed since [`Facade::saved`].
    pub(crate) fn changed(&self, state: &AccessState) -> bool {
        self.saved != Some(state.revision())
    }

    /// Notes that the application took `state` to save it.
    pub(crate) fn saved(&mut self, state: &AccessState) {
        self.saved = Some(state.revision());
    }

    /// Today, by the shared clock.
    pub(crate) fn today(&self) -> kontofux_fints::types::Date {
        self.clock.now().date()
    }
}
