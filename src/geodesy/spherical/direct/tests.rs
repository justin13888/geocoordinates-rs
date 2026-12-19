use super::*;
use crate::coord::{Crs, Height};
use crate::geodesy::{destination, geodesic_distance, initial_bearing, intermediate};
use crate::test_support::assert_close;

fn c(lat: f64, lon: f64) -> Coordinate {
    Coordinate::wgs84(lat, lon).unwrap()
}

/// `deg` of arc on the mean sphere.
fn arc(deg: f64) -> Length {
    Length::from_meters(MEAN_EARTH_RADIUS_M * deg.to_radians())
}

fn bearing(a: Coordinate, b: Coordinate) -> f64 {
    initial_bearing_spherical(a, b).unwrap()
}

#[track_caller]
fn assert_at(p: Result<Coordinate>, lat: f64, lon: f64) {
    let p = p.unwrap();
    assert_close(p.lat(), lat, 1e-12);
    assert_close(p.lon(), lon, 1e-12);
}

#[track_caller]
fn assert_invalid<T: core::fmt::Debug>(r: Result<T>, field: &str) {
    assert!(
        matches!(&r, Err(Error::InvalidValue { field: f, .. }) if *f == field),
        "{r:?}"
    );
}

#[test]
fn bearings_along_the_cardinal_directions() {
    let o = c(0.0, 0.0);
    assert_close(bearing(o, c(10.0, 0.0)), 0.0, 1e-12);
    assert_close(bearing(o, c(0.0, 10.0)), 90.0, 1e-12);
    assert_close(bearing(o, c(-10.0, 0.0)), 180.0, 1e-12);
    assert_close(bearing(o, c(0.0, -10.0)), 270.0, 1e-12);
    // The short way, across the antimeridian.
    assert_close(bearing(c(0.0, 179.0), c(0.0, -179.0)), 90.0, 1e-12);
}

#[test]
fn bearing_reference() {
    // sin 60°·cos 45° / (cos 30°·sin 45° − sin 30°·cos 45°·cos 60°)
    // reduces to tan β = 2√3 / (2√3 − 1).
    let root = 2.0 * 3.0_f64.sqrt();
    assert_close(
        bearing(c(30.0, 0.0), c(45.0, 60.0)),
        root.atan2(root - 1.0).to_degrees(),
        1e-12,
    );
}

#[test]
fn bearing_from_a_pole_follows_the_module_convention() {
    // From (90, λ) bearing β runs down meridian λ + 180° − β; from (−90, λ)
    // up meridian λ + β.
    assert_close(bearing(c(90.0, 10.0), c(0.0, 40.0)), 150.0, 1e-12);
    assert_close(bearing(c(-90.0, 10.0), c(0.0, 40.0)), 30.0, 1e-12);
}

#[test]
fn the_same_place_has_no_bearing() {
    for (a, b) in [
        (c(10.0, 20.0), c(10.0, 20.0)),
        (c(10.0, 180.0), c(10.0, -180.0)),
        (c(90.0, 0.0), c(90.0, 77.0)),
        (c(-90.0, 0.0), c(-90.0, 77.0)),
    ] {
        assert_invalid(initial_bearing_spherical(a, b), "points");
    }
    // Ten nanometers apart is two places.
    assert_close(bearing(c(0.0, 0.0), c(1e-13, 0.0)), 0.0, 1e-9);
}

#[test]
fn destinations_along_a_meridian_and_the_equator() {
    assert_at(
        destination_spherical(c(10.0, 20.0), 0.0, arc(30.0)),
        40.0,
        20.0,
    );
    assert_at(
        destination_spherical(c(0.0, 170.0), 90.0, arc(20.0)),
        0.0,
        -170.0,
    );
    // Over the pole, onto the far meridian.
    assert_at(
        destination_spherical(c(80.0, 20.0), 0.0, arc(20.0)),
        80.0,
        -160.0,
    );
    // From a pole, the bearing is read against the start's own meridian.
    assert_at(
        destination_spherical(c(90.0, 10.0), 150.0, arc(90.0)),
        0.0,
        40.0,
    );
}

#[test]
fn intermediate_reaches_both_ends_and_splits_the_arc() {
    let (a, b) = (c(40.0, -75.0), c(-35.0, 120.0));
    assert_at(intermediate_spherical(a, b, 0.0), 40.0, -75.0);
    assert_at(intermediate_spherical(a, b, 1.0), -35.0, 120.0);
    let whole = angular_distance_rad(a, b);
    let third = intermediate_spherical(a, b, 1.0 / 3.0).unwrap();
    assert_close(angular_distance_rad(a, third), whole / 3.0, 1e-14);
    assert_close(angular_distance_rad(third, b), whole * 2.0 / 3.0, 1e-14);
    let half = midpoint_spherical(a, b).unwrap();
    assert_close(angular_distance_rad(a, half), whole / 2.0, 1e-14);
    assert_close(angular_distance_rad(half, b), whole / 2.0, 1e-14);
}

#[test]
fn intermediate_of_coincident_and_antipodal_points_is_defined() {
    let a = c(12.0, 34.0);
    assert_at(intermediate_spherical(a, a, 0.5), 12.0, 34.0);
    // Every great circle joins antipodes: the midpoint is a quarter turn from
    // both, and the end is `b`.
    for (a, b) in [
        (c(0.0, 0.0), c(0.0, 180.0)),
        (c(30.0, 40.0), c(-30.0, -140.0)),
        (c(90.0, 0.0), c(-90.0, 0.0)),
    ] {
        let m = midpoint_spherical(a, b).unwrap();
        assert_close(
            angular_distance_rad(a, m),
            core::f64::consts::FRAC_PI_2,
            1e-12,
        );
        let end = intermediate_spherical(a, b, 1.0).unwrap();
        assert_close(angular_distance_rad(end, b), 0.0, 1e-12);
    }
}

#[test]
fn positions_keep_the_crs_and_drop_the_height() {
    let at = |lat, lon| {
        Coordinate::new(lat, lon, Crs::Tokyo)
            .unwrap()
            .with_height(Height::Ellipsoidal(5.0))
            .unwrap()
    };
    let (a, b) = (at(35.0, 139.0), at(36.0, 140.0));
    for p in [
        destination_spherical(a, 10.0, arc(1.0)),
        intermediate_spherical(a, b, 0.3),
        midpoint_spherical(a, b),
    ] {
        let p = p.unwrap();
        assert_eq!((p.crs(), p.height()), (Crs::Tokyo, None));
    }
}

#[test]
fn bad_arguments_are_rejected() {
    let (a, b) = (c(0.0, 0.0), c(10.0, 10.0));
    assert_invalid(destination_spherical(a, f64::NAN, arc(1.0)), "bearing_deg");
    for bad in [-1.0, f64::NAN, f64::INFINITY] {
        assert_invalid(
            destination_spherical(a, 0.0, Length::from_meters(bad)),
            "distance",
        );
    }
    for bad in [-1e-9, 1.0 + 1e-9, f64::NAN, f64::INFINITY] {
        assert_invalid(intermediate_spherical(a, b, bad), "fraction");
    }
    let tokyo = Coordinate::new(0.0, 0.0, Crs::Tokyo).unwrap();
    let gcj = Coordinate::new(30.0, 110.0, Crs::Gcj02).unwrap();
    let mismatch = |e: Error| assert!(matches!(e, Error::CrsMismatch { .. }), "{e:?}");
    mismatch(initial_bearing_spherical(a, tokyo).unwrap_err());
    mismatch(intermediate_spherical(a, tokyo, 0.5).unwrap_err());
    mismatch(destination_spherical(gcj, 0.0, arc(1.0)).unwrap_err());
    mismatch(intermediate_spherical(gcj, gcj, 0.5).unwrap_err());
    // A measurement reads any shared CRS's degrees as given.
    let gcj_north = Coordinate::new(31.0, 110.0, Crs::Gcj02).unwrap();
    assert_close(
        initial_bearing_spherical(gcj, gcj_north).unwrap(),
        0.0,
        1e-12,
    );
}

/// The documented error bounds, measured against the WGS-84 geodesic.
#[test]
fn errors_against_the_geodesic_are_bounded() {
    let steps = |lo: i32, hi: i32| (lo..=hi).map(|k| f64::from(k) * 5.0);
    let (mut bearing_deg, mut between) = (0.0_f64, 0.0_f64);
    for a in steps(-17, 17).map(|lat| c(lat, 0.0)) {
        for b in steps(-17, 17).flat_map(|lat| steps(0, 36).map(move |lon| c(lat, lon))) {
            let apart = angular_distance_rad(a, b).to_degrees();
            if !(1.0..120.0).contains(&apart) {
                continue;
            }
            let turn = bearing(a, b) - initial_bearing(a, b).unwrap();
            bearing_deg = bearing_deg.max(((turn + 540.0).rem_euclid(360.0) - 180.0).abs());
            let sphere = intermediate_spherical(a, b, 0.5).unwrap();
            let miss = geodesic_distance(sphere, intermediate(a, b, 0.5).unwrap()).unwrap();
            between = between.max(miss.meters() / geodesic_distance(a, b).unwrap().meters());
        }
    }
    assert!((0.18..0.2).contains(&bearing_deg), "{bearing_deg}");
    assert!((0.001..0.002).contains(&between), "{between}");

    let mut miss = 0.0_f64;
    for km in [1.0, 1_000.0, 10_000.0, 20_000.0] {
        let s = Length::from_meters(km * 1_000.0);
        for start in steps(-18, 18).map(|lat| c(lat, 0.0)) {
            for azimuth in steps(0, 71) {
                let sphere = destination_spherical(start, azimuth, s).unwrap();
                let exact = destination(start, azimuth, s).unwrap();
                miss = miss.max(geodesic_distance(sphere, exact).unwrap().meters() / s.meters());
            }
        }
    }
    assert!((0.0055..0.0056).contains(&miss), "{miss}");
}
