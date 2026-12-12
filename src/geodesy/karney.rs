//! Karney's geodesic algorithms, compiled in from a vendored fork of
//! `geographiclib-rs` 0.2.7 (MIT, Copyright (c) Charles Karney and the
//! geographiclib-rs authors; its `LICENSE` sits beside the sources).
//!
//! The fork is <https://github.com/justin13888/geographiclib-rs>. Its `libm`
//! branch differs from the 0.2.7 release only in calling the pure-Rust `libm`
//! crate for every transcendental, so a geodesic is bit-identical on every
//! target, and in what lets its sources mount here as plain modules: sibling
//! modules named through `super::`, test fixtures found from `file!()`, and the
//! item-level doc examples that name `geographiclib_rs` marked `ignore`. The
//! git submodule at `vendor/geographiclib-rs` tracks its `vendor` branch, which
//! is `libm` without the `Cargo.toml`, so `cargo package` ships the sources. The
//! fork is dropped once upstream ships a `libm` option, requested in
//! <https://github.com/georust/geographiclib-rs/issues/77> (STABILIZATION.md,
//! G59).
//!
//! Only the four modules the geodesic needs are mounted (`polygon_area` is
//! not). Their upstream unit tests run as part of this crate's, against the
//! GeodTest fixture in the submodule. The sources are compiled as edition 2024,
//! like the rest of this crate; nothing in them changes meaning across that.

// The vendored sources follow the C++ original rather than this crate's lints
// and formatting.
// `unexpected_cfgs`: the upstream tests read the fork's own `test_full` /
// `test_short` features, which this crate does not have.
#![allow(dead_code, unexpected_cfgs, clippy::all)]

#[rustfmt::skip]
#[path = "../../vendor/geographiclib-rs/src/geodesic.rs"]
mod geodesic;
#[rustfmt::skip]
#[path = "../../vendor/geographiclib-rs/src/geodesic_capability.rs"]
mod geodesic_capability;
#[rustfmt::skip]
#[path = "../../vendor/geographiclib-rs/src/geodesic_line.rs"]
mod geodesic_line;
#[rustfmt::skip]
#[path = "../../vendor/geographiclib-rs/src/geomath.rs"]
mod geomath;

pub(crate) use geodesic::{DirectGeodesic, Geodesic, InverseGeodesic};
