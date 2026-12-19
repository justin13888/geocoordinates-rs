//! Calls every FFI export that reads a grid cell's extent, and the short Plus
//! Code pair.

use geocoordinates_ffi::*;

#[test]
fn mgrs_south_west_is_the_corner_the_digits_name() {
    let corner = mgrs_south_west("18TWL8307".to_string()).unwrap();
    let utm = utm_from_coordinate(corner).unwrap();
    assert!((utm.easting_m - 583_000.0).abs() < 1e-6, "{utm:?}");
    assert!((utm.northing_m - 4_507_000.0).abs() < 1e-6, "{utm:?}");
    assert!(matches!(
        mgrs_south_west("18TWL830".to_string()),
        Err(GeoError::InvalidGridRef { grid, .. }) if grid == "MGRS"
    ));
}

#[test]
fn cell_bounds_are_the_cells_edges() {
    let hash = geohash_bounds("ezs42".to_string()).unwrap();
    assert_eq!((hash.south, hash.north), (42.583_007_812_5, 42.626_953_125));
    assert_eq!((hash.west, hash.east), (-5.625, -5.581_054_687_5));
    let code = plus_code_bounds("8FVC2222+22".to_string()).unwrap();
    assert_eq!((code.south, code.north), (47.0, 47.000_125));
    assert_eq!((code.west, code.east), (8.0, 8.000_125));
    assert_eq!((hash.crs, code.crs), (Crs::Wgs84, Crs::Wgs84));
    assert!(matches!(
        geohash_bounds("ail".to_string()),
        Err(GeoError::InvalidGridRef { grid, .. }) if grid == "geohash"
    ));
    assert!(matches!(
        plus_code_bounds("2222+22".to_string()),
        Err(GeoError::InvalidGridRef { grid, .. }) if grid == "Plus Code"
    ));
}
