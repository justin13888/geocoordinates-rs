use super::UtmHemisphere::{North, South};
use super::*;
use crate::grids::Utm;
use crate::test_support::assert_close;

fn c(lat: f64, lon: f64) -> Coordinate {
    Coordinate::wgs84(lat, lon).unwrap()
}

fn extended(lat: f64, lon: f64, zone: u8) -> ExtendedUtm {
    ExtendedUtm::try_from_coordinate(c(lat, lon), zone).unwrap()
}

#[track_caller]
fn assert_invalid(r: Result<ExtendedUtm>, expected: &str) {
    assert!(
        matches!(&r, Err(Error::InvalidValue { field, .. }) if *field == expected),
        "{r:?}"
    );
}

#[test]
fn matches_geographiclib_far_outside_the_zone() {
    // GeographicLib 2.5 `TransverseMercatorExact` in long double, on the exact
    // values of these f64s: (lat, lon, zone, easting, northing).
    for &(lat, lon, zone, easting, northing) in &[
        (48.0, 15.0, 32, 947_487.189_782_609_3, 5_333_742.747_973_296),
        (
            10.25,
            37.5,
            32,
            3_749_553.735_954_363_5,
            1_286_520.710_788_841,
        ),
        (
            -35.5,
            -17.0,
            32,
            -1_882_978.862_384_61,
            5_744_294.781_095_864,
        ),
        (
            83.5,
            -20.0,
            32,
            148_579.985_884_561_74,
            9_362_623.499_765_41,
        ),
        // Across the antimeridian from zone 60 (177°E).
        (
            -17.0,
            -177.0,
            60,
            1_139_635.528_812_821_4,
            8_110_627.314_924_75,
        ),
    ] {
        let utm = extended(lat, lon, zone);
        assert_eq!(utm.zone(), zone);
        assert_eq!(utm.hemisphere(), if lat < 0.0 { South } else { North });
        assert_close(utm.easting_m(), easting, 1e-8);
        assert_close(utm.northing_m(), northing, 1e-8);
        let back = ExtendedUtm::new(zone, utm.hemisphere(), easting, northing)
            .unwrap()
            .to_coordinate();
        assert_close(back.lat(), lat, 1e-13);
        assert_close(back.lon(), lon, 1e-12);
    }
}

#[test]
fn in_its_own_zone_it_is_utm() {
    for (lat, lon) in [(40.7128, -74.006), (-33.8568, 151.2153), (0.0, 1.0)] {
        let utm = Utm::try_from_coordinate(c(lat, lon)).unwrap();
        let own = extended(lat, lon, utm.zone());
        assert_eq!(
            (own.hemisphere(), own.easting_m(), own.northing_m()),
            (utm.hemisphere(), utm.easting_m(), utm.northing_m())
        );
        assert_eq!(own.to_coordinate(), utm.to_coordinate());
    }
    // The Norway exception is a rule for choosing a zone, so it does not bind
    // a caller who names one.
    assert_eq!(Utm::zone_for(c(60.0, 5.0)).unwrap(), 32);
    assert_eq!(extended(60.0, 5.0, 31).zone(), 31);
}

#[test]
fn wraps_across_the_antimeridian_both_ways() {
    let west = extended(10.0, 179.0, 1); // zone 1's meridian is 177°W
    assert!(west.easting_m() < 100_000.0);
    assert_close(west.to_coordinate().lon(), 179.0, 1e-12);
    let east = extended(10.0, -179.0, 60); // zone 60's is 177°E
    assert!(east.easting_m() > 900_000.0);
    assert_close(east.to_coordinate().lon(), -179.0, 1e-12);
    // 180° itself is read back as -180°.
    assert_eq!(extended(10.0, 180.0, 60).to_coordinate().lon(), -180.0);
}

#[test]
fn every_position_made_is_accepted_back() {
    // The domain's edges and corners, where the inverse may land a hair out.
    let below = |x: f64| f64::from_bits(x.to_bits() - 1);
    for lat in [-80.0, -45.0, -1e-9, 0.0, 1e-9, 60.0, below(84.0)] {
        for d_lon in [-30.0, -29.9, -3.0, 0.0, 3.0, 29.9, 30.0] {
            for zone in [1, 31, 60] {
                let lon = half_turn(central_meridian(zone) + d_lon);
                let utm = extended(lat, lon, zone);
                let again =
                    ExtendedUtm::new(zone, utm.hemisphere(), utm.easting_m(), utm.northing_m());
                assert_eq!(again, Ok(utm), "{lat}, {lon} in zone {zone}");
                let back = utm.to_coordinate();
                assert_close(back.lat(), lat, 1e-13);
                assert_close(half_turn(back.lon() - lon), 0.0, 1e-12);
                assert_eq!(
                    extended(back.lat(), back.lon(), zone).hemisphere(),
                    utm.hemisphere()
                );
            }
        }
    }
}

#[test]
fn new_guards_each_field() {
    assert_invalid(ExtendedUtm::new(0, North, 5e5, 0.0), "zone");
    assert_invalid(ExtendedUtm::new(61, North, 5e5, 0.0), "zone");
    for bad in [f64::NAN, f64::INFINITY, -3.2e6, 4.2e6] {
        assert_invalid(ExtendedUtm::new(32, North, bad, 0.0), "easting");
    }
    for bad in [f64::NAN, f64::NEG_INFINITY, -1.0, 9_999_000.0] {
        assert_invalid(ExtendedUtm::new(32, North, 5e5, bad), "northing");
    }
    // Inside the numeric ranges, outside the image: 31° from the meridian, and
    // north of 84°.
    assert_invalid(ExtendedUtm::new(32, North, 4_050_000.0, 0.0), "easting");
    assert_invalid(
        ExtendedUtm::new(32, South, -3_050_000.0, 9_999_999.0),
        "easting",
    );
    assert_invalid(ExtendedUtm::new(32, North, 5e5, 9_900_000.0), "northing");
    assert_invalid(ExtendedUtm::new(32, South, 5e5, 1_000_000.0), "northing");
}

#[test]
fn try_from_coordinate_rejects_what_the_grid_does_not_cover() {
    let outside = |lat, lon, zone| {
        let r = ExtendedUtm::try_from_coordinate(c(lat, lon), zone);
        assert!(
            matches!(
                r,
                Err(Error::OutsideDomain { operation: "UTM", lat: a, lon: o }) if (a, o) == (lat, lon)
            ),
            "{r:?}"
        );
    };
    outside(84.0, 9.0, 32);
    outside(-80.1, 9.0, 32);
    outside(0.0, 39.001, 32);
    outside(0.0, -21.001, 32);
    outside(0.0, -171.0, 32);
    assert_invalid(ExtendedUtm::try_from_coordinate(c(0.0, 0.0), 0), "zone");
    assert_invalid(ExtendedUtm::try_from_coordinate(c(0.0, 0.0), 61), "zone");
    let gcj = Coordinate::gcj02(39.9, 116.4).unwrap();
    assert!(matches!(
        ExtendedUtm::try_from_coordinate(gcj, 50),
        Err(Error::CrsMismatch { .. })
    ));
}

#[cfg(feature = "serde")]
#[test]
fn serde_round_trips_and_rejects_out_of_domain_records() {
    let utm = ExtendedUtm::new(32, North, 947_487.25, 5_333_742.5).unwrap();
    let json = serde_json::to_string(&utm).unwrap();
    assert_eq!(serde_json::from_str::<ExtendedUtm>(&json).unwrap(), utm);
    let far = r#"{"zone":32,"hemisphere":"North","easting":4050000.0,"northing":0.0}"#;
    assert!(serde_json::from_str::<ExtendedUtm>(far).is_err());
}
