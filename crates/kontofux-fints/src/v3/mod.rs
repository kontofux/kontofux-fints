//! The delimiter syntax shared by HBCI 2.2 and FinTS 3.0.
//!
//! **Unstable:** not covered by semver (docs/API.md §2); feature `unstable-protocol`.
//!
//! Layer (a), [`wire`], turns bytes into raw segments and back. Layer (b),
//! [`segment`], gives segments types, and [`message`] frames them into
//! messages. Nothing above layer (c) exposes this
//! syntax, so a second protocol family (FinTS 4, XML) can be added beside
//! this module without touching consumers (docs/ARCHITECTURE.md §13).

pub mod message;
pub mod segment;
pub mod wire;
