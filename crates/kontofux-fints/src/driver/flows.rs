//! What the machine needs to know of each kind of flow besides the engine's
//! own types: what of a challenge the record keeps, what a finished flow
//! says about an order, and what opens the answers.

use std::convert::Infallible;

use crate::dialog::{
    Anonymous, Authenticated, End, Exec, Executed, FetchKeys, Flow, KeyDone, KeyFlow, KeyManagement, KeysFetched, Open,
    Opened, Operation, Phase,
};
use crate::error::Error;
use crate::feedback::Reply;
use crate::journal::{IntentId, StoredChallenge};
use crate::sca::Challenge;
use crate::security::Credentials;

/// What a flow can suspend with, as far as the record is concerned.
pub(crate) trait Storable {
    /// The challenge in the form the record keeps.
    fn stored(&self) -> Option<StoredChallenge>;

    /// Marks the challenge as one of a call with a dialog of its own.
    fn mark_alone(&mut self);
}

impl Storable for Infallible {
    fn stored(&self) -> Option<StoredChallenge> {
        match *self {}
    }

    fn mark_alone(&mut self) {
        match *self {}
    }
}

impl<O: Operation> Storable for Challenge<O> {
    fn stored(&self) -> Option<StoredChallenge> {
        Some(StoredChallenge { kind: self.kind(), dialog: self.dialog().clone(), bytes: self.to_bytes() })
    }

    fn mark_alone(&mut self) {
        self.suspended_mut().alone = true;
    }
}

/// What a finished flow says about the order of its last request.
pub(crate) trait Settles {
    /// Whether the bank accepted an order.
    fn accepted(&self) -> bool;

    /// The error the flow finished with while its dialog lives on.
    fn error_mut(&mut self) -> Option<&mut Error> {
        None
    }

    /// Names the record entry of the order the bank accepted.
    fn name_intent(&mut self, _id: IntentId) {}
}

impl<P: Phase> Settles for Opened<P> {
    fn accepted(&self) -> bool {
        false
    }
}

impl Settles for Reply<()> {
    fn accepted(&self) -> bool {
        false
    }
}

impl Settles for KeysFetched {
    fn accepted(&self) -> bool {
        false
    }
}

/// Key management carries no order (HBCI B.6.2: "separate Nachrichten").
impl<K: KeyManagement> Settles for KeyDone<K> {
    fn accepted(&self) -> bool {
        false
    }
}

impl<O: Operation> Settles for Executed<O> {
    fn accepted(&self) -> bool {
        self.outcome.is_ok()
    }

    fn error_mut(&mut self) -> Option<&mut Error> {
        self.outcome.as_mut().err()
    }

    fn name_intent(&mut self, id: IntentId) {
        if let Ok(reply) = &mut self.outcome {
            reply.intent = Some(id);
        }
    }
}

/// What opens the answers of a flow ([`Flow::Keys`]), held by the call
/// until the answer arrives: the credentials of the call, owned ones (what
/// a PIN change leaves the user with), or nothing in an anonymous dialog.
pub(crate) trait Opener<F: Flow>: Send {
    /// The keys for one answer.
    fn keys(&self) -> F::Keys<'_>;
}

macro_rules! opened_with_credentials {
    ($($flow:ty $(, $generic:ident: $bound:path)?);* $(;)?) => {
        $(
            impl<'c $(, $generic: $bound)?> Opener<$flow> for &'c Credentials {
                fn keys(&self) -> &Credentials {
                    self
                }
            }
        )*
    };
}

opened_with_credentials! {
    Open<Authenticated>;
    End<Authenticated>;
    Exec<O>, O: Operation;
    KeyFlow<K>, K: KeyManagement;
}

impl Opener<End<Authenticated>> for Credentials {
    fn keys(&self) -> &Credentials {
        self
    }
}

impl Opener<Open<Anonymous>> for () {
    fn keys(&self) {}
}

impl Opener<End<Anonymous>> for () {
    fn keys(&self) {}
}

impl Opener<FetchKeys> for () {
    fn keys(&self) {}
}
