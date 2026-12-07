//! Managing the user's TAN media [PINTAN C.3]: mobile phones for mobileTAN
//! and TAN generators, as far as the user only types values (no reader is
//! attached). Listing the media is [`TanMedia`](crate::dialog::TanMedia).
//!
//! | Operation | Segment | Output |
//! |---|---|---|
//! | [`RegisterMobile`] | `HKMTR` (or `HKMTS`) 3 [PINTAN C.3.4.1] | [`MobileRegistration`] |
//! | [`ActivateMobile`] | `HKMTF` 3 or 1 [PINTAN C.3.4.2, E.2.3.2] | `()` |
//! | [`ChangeMobile`] | `HKMTA` (or `HKMTB`) 3 [PINTAN C.3.4.3] | [`MobileRegistration`] |
//! | [`RemoveTanMedium`] | `HKTML` 2 or 1 [PINTAN C.3.4.4, E.2.3.4] | `()` |
//! | [`ActivateTanGenerator`] | `HKTAU` 3 or 1 [PINTAN C.3.2, E.2.2] | `()` |
//! | [`SynchronizeTanGenerator`] | `HKTSY` 1 [PINTAN C.3.3] | `()` |
//!
//! Where the bank needs strong customer authentication for them is its
//! parameter data's decision (`HIPINS`), as for every transaction. Some
//! must work without it: a TAN generator out of step cannot produce a TAN
//! the bank accepts, so its synchronisation runs in a dialog of its own
//! whose initialisation names `HKTSY` [PINTAN B.4.3.1.4]
//! ([`Dialog::open_for`](crate::dialog::Dialog::open_for)).
//!
//! Not here: transmitting HHD or Secoder information (`HKHSI`, PINTAN
//! C.3.1.2), which describes a reader device, and the TAN consumption of
//! TAN lists (`HKTAZ`, PINTAN C.4.1), whose list status codes the
//! specification does not define.

mod generator;
mod mobile;
mod remove;

pub use self::generator::{ActivateTanGenerator, SynchronizeTanGenerator};
pub use self::mobile::{ActivateMobile, ChangeMobile, MobileRegistration, RegisterMobile};
pub use self::remove::{Removal, RemoveTanMedium};
