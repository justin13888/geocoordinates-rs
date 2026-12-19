//! Calls every `ExtendedUtm` export: UTM on the grid of a chosen zone.

use geocoordinates_ffi::*;

fn wgs84(lat: f64, lon: f64) -> Coordinate {
    coordinate_new(lat, lon, Crs::Wgs84).unwrap()
}

#[test]
fn extended_utm_projects_outside_the_zone_and_back() {
    // GeographicLib: 48°N 15°E on zone 32's grid (central meridian 9°E).
    let utm = extended_utm_from_coordinate(wgs84(48.0, 15.0), 32).unwrap();
    assert_eq!((utm.zone, utm.hemisphere), (32, UtmHemisphere::North));
    assert!((utm.easting_m - 947_487.189_782_609).abs() < 1e-6);
    assert!((utm.northing_m - 5_333_742.747_973_296).abs() < 1e-6);
    assert_eq!(extended_utm_validate(utm), Ok(()));
    let back = extended_utm_to_coordinate(utm).unwrap();
    assert!((back.lat - 48.0).abs() < 1e-12 && (back.lon - 15.0).abs() < 1e-12);
}

#[test]
fn extended_utm_rejects_what_the_grid_does_not_cover() {
    assert!(matches!(
        extended_utm_from_coordinate(wgs84(0.0, 60.0), 32),
        Err(GeoError::OutsideDomain { operation, .. }) if operation == "UTM"
    ));
    assert!(matches!(
        extended_utm_from_coordinate(wgs84(0.0, 9.0), 61),
        Err(GeoError::InvalidValue { field, .. }) if field == "zone"
    ));
    let far = ExtendedUtm {
        zone: 32,
        hemisphere: UtmHemisphere::North,
        easting_m: 4_050_000.0,
        northing_m: 0.0,
    };
    for error in [
        extended_utm_validate(far).unwrap_err(),
        extended_utm_to_coordinate(far).unwrap_err(),
    ] {
        assert!(matches!(error, GeoError::InvalidValue { field, .. } if field == "easting"));
    }
}
