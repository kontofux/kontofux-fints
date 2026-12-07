//! Tier-2 items (docs/API.md §2) used through a driver, with the test
//! support of the consumer API tests: `op::Custom` sends any request
//! segment through the whole dialog machinery.
//!
//! Kept apart from `tests/api`, which uses the stable surface only
//! (`tests/layering.rs` checks it), because these items are not covered by
//! semver and need the feature `unstable-protocol`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

// The test kit (a development dependency) enables the feature; a set-up
// without it would otherwise compile an empty binary and pass.
#[cfg(not(feature = "unstable-protocol"))]
compile_error!("these tests need the feature `unstable-protocol` (through kontofux-fints-testkit)");

// The consumer API tests' support, shared as source: this binary uses part
// of it.
#[macro_use]
#[allow(dead_code)]
#[path = "../api/support/mod.rs"]
mod support;

mod custom;
