//! The crate-private supertrait behind every sealed trait.

/// Implemented only inside this crate. A public trait with this supertrait
/// can be used, but not implemented, by other crates.
pub trait Sealed {}
