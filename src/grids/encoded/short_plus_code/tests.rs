//! Shortening and recovering beyond the official data in
//! `tests/open_location_code.rs`.

use super::*;
use crate::{Crs, Error};

fn wgs(lat: f64, lon: f64) -> Coordinate {
    Coordinate::wgs84(lat, lon).unwrap()
}

fn recover(short: &str, lat: f64, lon: f64) -> String {
    ShortPlusCode::parse(short)
        .unwrap()
        .recover_nearest(wgs(lat, lon))
        .unwrap()
        .into()
}

#[test]
fn shortens_and_recovers_across_the_antimeridian() {
    // 179.999 9° E and 179.999 9° W are 0.000 2° apart.
    let east = PlusCode::encode(wgs(-17.0, 179.999_9), 10).unwrap();
    let reference = wgs(-17.0, -179.999_9);
    let short = east.shorten(reference).unwrap().unwrap();
    assert_eq!(short.as_str().len(), 3, "{short}");
    assert_eq!(short.recover_nearest(reference).unwrap(), east);
    let west = PlusCode::encode(reference, 10).unwrap();
    for lon in [179.999_9, 180.0, -180.0] {
        let reference = wgs(-17.0, lon);
        let short = west.shorten(reference).unwrap().unwrap();
        assert_eq!(short.recover_nearest(reference).unwrap(), west, "{lon}");
    }
}

#[test]
fn recovering_never_leaves_the_globe() {
    // The nearest match to a pole in the next cell over does not exist.
    assert_eq!(recover("222222+22", 89.9, 0.0), "CF222222+22");
    assert_eq!(recover("222222+22", 90.0, 0.0), "CF222222+22");
    assert_eq!(recover("XXXXXX+XX", -90.0, 0.0), "2CXXXXXX+XX");
}

#[test]
fn digits_past_the_fifteenth_are_kept() {
    assert_eq!(recover("9G8F+6W22222222", 47.4, 8.6), "8FVC9G8F+6W22222222");
}

#[test]
fn an_eight_digit_code_keeps_two_digits() {
    let code = PlusCode::parse("8FVC9G8F+").unwrap();
    let center = *code.decode().value();
    assert_eq!(code.shorten(center).unwrap().unwrap().as_str(), "8F+");
    assert_eq!(recover("8F+", center.lat(), center.lon()), "8FVC9G8F+");
}

#[test]
fn a_padded_code_does_not_shorten() {
    let code = PlusCode::parse("8FVC0000+").unwrap();
    let center = *code.decode().value();
    assert_eq!(code.shorten(center).unwrap(), None);
}

#[test]
fn parse_rejects_what_is_not_a_short_code() {
    for bad in [
        "",
        "+",
        "2",
        "22",
        "2+22",
        "22+2",
        "+2",
        "0000+",
        "2200+",
        "2222+22+22",
        "22é+22",
        "222A+22",
        "8FVC2222+22",
        "8FVC222222+22",
    ] {
        assert!(
            matches!(
                ShortPlusCode::parse(bad),
                Err(Error::InvalidGridRef {
                    grid: "Plus Code",
                    ..
                })
            ),
            "{bad}"
        );
    }
    let error = ShortPlusCode::parse("8FVC2222+22").unwrap_err();
    assert_eq!(
        error.to_string(),
        r#"invalid Plus Code reference: "8FVC2222+22" is not a short Plus Code"#
    );
}

#[test]
fn the_reference_must_be_wgs84() {
    let gcj = Coordinate::gcj02(47.4, 8.6).unwrap();
    let code = PlusCode::parse("8FVC9G8F+6W").unwrap();
    let short = ShortPlusCode::parse("9G8F+6W").unwrap();
    for error in [
        code.shorten(gcj).unwrap_err(),
        short.recover_nearest(gcj).unwrap_err(),
    ] {
        assert!(matches!(
            error,
            Error::CrsMismatch {
                expected: Crs::Wgs84,
                found: Crs::Gcj02
            }
        ));
    }
}

#[cfg(feature = "serde")]
#[test]
fn serializes_as_its_canonical_string() {
    let short: ShortPlusCode = serde_json::from_str(r#""9g8f+6w""#).unwrap();
    assert_eq!(serde_json::to_string(&short).unwrap(), r#""9G8F+6W""#);
    assert!(serde_json::from_str::<ShortPlusCode>(r#""8FVC9G8F+6W""#).is_err());
}

proptest::proptest! {
    /// A shortened code recovers from its reference, wherever that lies.
    #[test]
    fn shorten_then_recover_is_the_same_code(
        lat in -90.0_f64..=90.0,
        lon in -180.0_f64..=180.0,
        (lat_off, lon_off) in (-1.0_f64..1.0, -1.0_f64..1.0),
        scale in proptest::sample::select(vec![0.4, 0.02, 0.001]),
        length in proptest::sample::select(vec![8_u8, 10, 11, 15]),
    ) {
        let reference = wgs(lat, lon);
        let near = wgs(
            (lat + lat_off * scale).clamp(-90.0, 90.0),
            crate::angle::wrap_longitude(lon + lon_off * scale),
        );
        let code = PlusCode::encode(near, length).unwrap();
        if let Some(short) = code.shorten(reference).unwrap() {
            proptest::prop_assert_eq!(ShortPlusCode::parse(short.as_str()).unwrap(), short.clone());
            proptest::prop_assert_eq!(short.recover_nearest(reference).unwrap(), code);
        } else {
            proptest::prop_assert!(scale > 0.1);
        }
    }
}
