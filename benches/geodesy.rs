//! Per-call timings for the core routines whose maths runs through `libm`: the
//! Karney geodesic, the spherical and rhumb-line routines, the geodesic path
//! routines, ECEF, UTM and the GCJ-02 inverse. STABILIZATION.md records them
//! before and after the move off `std`'s platform maths. It uses no benchmark
//! framework, so it adds no dependency: `cargo bench --bench geodesy`.

mod support;

use std::hint::black_box;
use std::time::Instant;

use support::Rng;

use geocoordinates::china::Wgs84;
use geocoordinates::geodesy::{
    Ecef, cross_track_distance, destination, geodesic_distance, haversine_distance,
    initial_bearing, intersection, rhumb_distance,
};
use geocoordinates::grids::Utm;
use geocoordinates::{Coordinate, Length};

const PAIRS: usize = 100_000;
/// The iterative path routines are slower per call, so they get fewer calls.
const PATH_CALLS: usize = 10_000;

/// Times `f` over every item and prints the mean time per call.
fn time<T>(name: &str, items: &[T], mut f: impl FnMut(&T)) {
    let start = Instant::now();
    for item in items {
        f(item);
    }
    let per_call = start.elapsed() / u32::try_from(items.len()).expect("few calls");
    println!("{name}: {per_call:?}/call");
}

fn main() -> geocoordinates::Result<()> {
    let mut rng = Rng(42);
    let pairs: Vec<(Coordinate, Coordinate)> =
        (0..PAIRS).map(|_| (rng.sphere(), rng.sphere())).collect();
    let triples: Vec<(Coordinate, Coordinate, Coordinate)> = (0..PATH_CALLS)
        .map(|_| (rng.sphere(), rng.sphere(), rng.sphere()))
        .collect();
    // Points inside China, where the GCJ-02 offset applies.
    let china: Vec<Wgs84> = (0..PAIRS)
        .map(|_| Wgs84::new(20.0 + 20.0 * rng.unit(), 100.0 + 20.0 * rng.unit()))
        .collect::<geocoordinates::Result<_>>()?;
    let far = Length::from_meters(1_234_567.0);

    time("geodesic_distance", &pairs, |&(a, b)| {
        black_box(geodesic_distance(a, b).ok());
    });
    time("initial_bearing", &pairs, |&(a, b)| {
        black_box(initial_bearing(a, b).ok());
    });
    time("destination", &pairs, |&(a, _)| {
        black_box(destination(a, 37.0, far).ok());
    });
    time("haversine_distance", &pairs, |&(a, b)| {
        black_box(haversine_distance(a, b).ok());
    });
    time("rhumb_distance", &pairs, |&(a, b)| {
        black_box(rhumb_distance(a, b).ok());
    });
    time("cross_track_distance", &triples, |&(p, a, b)| {
        black_box(cross_track_distance(p, a, b).ok());
    });
    time("intersection", &triples, |&(a, b, _)| {
        black_box(intersection(a, 30.0, b, 300.0).ok());
    });
    time("Ecef::try_from_coordinate", &pairs, |&(a, _)| {
        black_box(Ecef::try_from_coordinate(a).ok());
    });
    time("Utm::try_from_coordinate", &pairs, |&(a, _)| {
        black_box(Utm::try_from_coordinate(a).ok());
    });
    time("Wgs84::to_gcj02", &china, |&w| {
        black_box(w.to_gcj02());
    });
    time("Gcj02::to_wgs84_refined", &china, |&w| {
        black_box(w.to_gcj02().to_wgs84_refined());
    });
    Ok(())
}
