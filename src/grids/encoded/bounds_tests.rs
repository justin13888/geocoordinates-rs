//! The cell extents `Geohash::bounds` and `PlusCode::bounds` return.

use super::*;
use crate::angle::wrap_longitude;

fn wgs(lat: f64, lon: f64) -> Coordinate {
    Coordinate::wgs84(lat, lon).unwrap()
}

/// `(south, west, north, east)`.
fn edges(bounds: GeoBounds) -> (f64, f64, f64, f64) {
    assert_eq!(bounds.crs(), Crs::Wgs84);
    (bounds.south(), bounds.west(), bounds.north(), bounds.east())
}

fn geohash(code: &str) -> GeoBounds {
    Geohash::parse(code).unwrap().bounds()
}

fn plus(code: &str) -> GeoBounds {
    PlusCode::parse(code).unwrap().bounds()
}

#[test]
fn cells_at_the_corners_of_the_world() {
    assert_eq!(edges(geohash("0")), (-90.0, -180.0, -45.0, -135.0));
    assert_eq!(edges(geohash("z")), (45.0, 135.0, 90.0, 180.0));
    assert_eq!(edges(plus("22000000+")), (-90.0, -180.0, -70.0, -160.0));
    assert_eq!(edges(plus("CV000000+")), (70.0, 160.0, 90.0, 180.0));
}

#[test]
fn every_plus_code_length_has_its_own_resolution() {
    // Five pair digits of latitude and longitude, then a 5 × 4 grid per digit.
    for (length, height, width) in [
        (2, 20.0, 20.0),
        (4, 1.0, 1.0),
        (6, 0.05, 0.05),
        (8, 0.002_5, 0.002_5),
        (10, 0.000_125, 0.000_125),
        (11, 0.000_025, 0.000_031_25),
        (12, 0.000_005, 0.000_007_812_5),
        (15, 4e-8, 1.220_703_125e-7),
    ] {
        let code = PlusCode::encode(wgs(20.0, 20.0), length).unwrap();
        let (south, west, north, east) = edges(code.bounds());
        let close = |a: f64, b: f64| (a - b).abs() < 1e-13;
        assert!(close(north - south, height), "{code}: {}", north - south);
        assert!(close(east - west, width), "{code}: {}", east - west);
    }
}

#[test]
fn neighboring_plus_codes_share_their_edges_exactly() {
    // 1 / 3 of a degree lies on no cell edge, so every edge here is rounded.
    for length in [2, 4, 6, 8, 10, 11, 12, 13, 14, 15] {
        let cell = PlusCode::encode(wgs(1.0 / 3.0, -1.0 / 3.0), length).unwrap();
        let (south, west, north, east) = edges(cell.bounds());
        // A point just inside the next cell north and east.
        let next = wgs(north + (north - south) / 2.0, east + (east - west) / 2.0);
        let next = PlusCode::encode(next, length).unwrap().bounds();
        assert_eq!((next.south(), next.west()), (north, east), "{length}");
    }
}

/// A written edge belongs to the cell it starts, however its `f64` rounds.
#[test]
fn a_point_written_on_an_edge_starts_its_plus_code_cell() {
    for (lat, lon, length, code) in [
        (40.6, 129.7, 8, "8QGFJP22+"),
        (0.0, 0.0, 10, "6FG22222+22"),
        (-0.0, -0.0, 10, "6FG22222+22"),
        // Just below an edge, by less than any cell.
        (-1e-9, -1e-9, 10, "6CFXXXXX+XX"),
        (-1e-300, -1e-300, 15, "6CFXXXXX+XXXXXXX"),
        (1e-300, 1e-300, 10, "6FG22222+22"),
        (90.0, 180.0, 10, "C2X2X2X2+X2"),
        (-90.0, -180.0, 10, "22222222+22"),
    ] {
        let got = PlusCode::encode(wgs(lat, lon), length).unwrap();
        assert_eq!(got.as_str(), code, "{lat} {lon}");
    }
}

proptest::proptest! {
    #[test]
    fn a_cell_holds_its_point_and_its_center(
        lat in -90.0_f64..=90.0,
        lon in -180.0_f64..180.0,
        length in 1_u8..=12,
    ) {
        let point = wgs(lat, lon);
        let hash = Geohash::encode(point, length).unwrap();
        proptest::prop_assert!(hash.bounds().contains(*hash.decode().value()).unwrap());
        // A Plus Code's edges round as the point did, so this holds down to the
        // finest cells.
        for length in [2, 10, 11, 15] {
            let code = PlusCode::encode(point, length).unwrap();
            proptest::prop_assert!(code.bounds().contains(point).unwrap());
        }
        // Encoding wraps the longitude first, which can move it by an ulp.
        let wrapped = wgs(lat, wrap_longitude(lon));
        proptest::prop_assert!(hash.bounds().contains(wrapped).unwrap());
        let code = PlusCode::encode(point, 10).unwrap();
        proptest::prop_assert!(code.bounds().contains(*code.decode().value()).unwrap());
    }
}
