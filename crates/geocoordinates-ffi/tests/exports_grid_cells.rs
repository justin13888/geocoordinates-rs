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

#[test]
fn short_plus_codes_shorten_and_recover() {
    let zurich = coordinate_new(47.4, 8.6, Crs::Wgs84).unwrap();
    let gcj = coordinate_new(47.4, 8.6, Crs::Gcj02).unwrap();
    let (full, short) = ("8FVC9G8F+6W".to_string(), "9G8F+6W".to_string());
    let shortened = plus_code_shorten(full.clone(), zurich).unwrap();
    assert_eq!(shortened, Some(short.clone()));
    assert_eq!(plus_code_shorten("8FVC0000+".to_string(), zurich), Ok(None));
    let recovered = short_plus_code_recover_nearest(short.clone(), zurich).unwrap();
    assert_eq!(recovered, full);
    let canonical = short_plus_code_canonicalize(" 9g8f+6w".to_string()).unwrap();
    assert_eq!(canonical, short);

    for error in [
        plus_code_shorten(short.clone(), zurich).unwrap_err(),
        short_plus_code_recover_nearest(full.clone(), zurich).unwrap_err(),
        short_plus_code_canonicalize(full.clone()).unwrap_err(),
    ] {
        assert!(
            matches!(&error, GeoError::InvalidGridRef { grid, .. } if grid == "Plus Code"),
            "{error:?}"
        );
    }
    assert!(matches!(
        plus_code_shorten(full, gcj),
        Err(GeoError::CrsMismatch { .. })
    ));
    assert!(matches!(
        short_plus_code_recover_nearest(short, gcj),
        Err(GeoError::CrsMismatch { .. })
    ));
}
