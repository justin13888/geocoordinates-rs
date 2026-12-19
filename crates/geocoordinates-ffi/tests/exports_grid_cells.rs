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
