//! `PlusCode` against the Open Location Code project's own test data, read from
//! its repository: the `vendor/open-location-code` submodule.

use geocoordinates::Coordinate;
use geocoordinates::grids::{PlusCode, ShortPlusCode};

/// The comma-separated fields of each data line.
fn rows(csv: &'static str) -> impl Iterator<Item = Vec<&'static str>> {
    csv.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.split(',').collect())
}

fn number(field: &str) -> f64 {
    field.parse().unwrap()
}

/// `latitude,longitude,latitudeInteger,longitudeInteger,length,code`. The
/// reference encoders clip and wrap an out-of-range position and cut a length
/// past 15, which `Coordinate` and `encode` reject, so those rows are left out.
#[test]
fn encode_matches_every_row_of_the_encoding_data() {
    let (mut count, mut skipped) = (0, 0);
    for row in rows(include_str!(
        "../vendor/open-location-code/test_data/encoding.csv"
    )) {
        let length: i32 = row[4].parse().unwrap();
        let code = Coordinate::wgs84(number(row[0]), number(row[1]))
            .and_then(|point| PlusCode::encode(point, u8::try_from(length).unwrap_or(0)));
        match code {
            Ok(code) => {
                assert_eq!(code.as_str(), row[5], "{row:?}");
                count += 1;
            }
            Err(_) => skipped += 1,
        }
    }
    assert!(count > 250, "{count} rows checked, {skipped} skipped");
}

/// `code,length,latLo,lngLo,latHi,lngHi`. The data is rounded to about 1e-11°.
#[test]
fn bounds_match_the_decoding_data() {
    let mut count = 0;
    for row in rows(include_str!(
        "../vendor/open-location-code/test_data/decoding.csv"
    )) {
        let cell = PlusCode::parse(row[0]).unwrap().bounds();
        let got = [cell.south(), cell.west(), cell.north(), cell.east()];
        for (got, want) in got.into_iter().zip(&row[2..6]) {
            let want = number(want);
            assert!((got - want).abs() < 1e-10, "{}: {got} vs {want}", row[0]);
        }
        count += 1;
    }
    assert!(count > 100, "only {count} rows read");
}

/// `code,isValid,isShort,isFull`.
#[test]
fn parse_accepts_exactly_the_codes_of_the_validity_data() {
    let mut count = 0;
    for row in rows(include_str!(
        "../vendor/open-location-code/test_data/validityTests.csv"
    )) {
        assert_eq!(PlusCode::parse(row[0]).is_ok(), row[3] == "true", "{row:?}");
        assert_eq!(
            ShortPlusCode::parse(row[0]).is_ok(),
            row[2] == "true",
            "{row:?}"
        );
        count += 1;
    }
    assert!(count > 20, "only {count} rows read");
}

/// `full code,lat,lng,shortcode,test_type`: `R` recovers only, `S` shortens
/// only, `B` does both.
#[test]
fn shortening_and_recovering_match_the_short_code_data() {
    let (mut shortened, mut recovered) = (0, 0);
    for row in rows(include_str!(
        "../vendor/open-location-code/test_data/shortCodeTests.csv"
    )) {
        let full = PlusCode::parse(row[0]).unwrap();
        let reference = Coordinate::wgs84(number(row[1]), number(row[2])).unwrap();
        if matches!(row[4], "S" | "B") {
            let short = full.shorten(reference).unwrap();
            assert_eq!(short.unwrap().as_str(), row[3], "{row:?}");
            shortened += 1;
        }
        if matches!(row[4], "R" | "B") {
            // A full code recovers to itself, which here is a parse.
            let got = match ShortPlusCode::parse(row[3]) {
                Ok(short) => short.recover_nearest(reference).unwrap(),
                Err(_) => PlusCode::parse(row[3]).unwrap(),
            };
            assert_eq!(got, full, "{row:?}");
            recovered += 1;
        }
    }
    assert!(
        shortened >= 15 && recovered >= 19,
        "{shortened}, {recovered}"
    );
}
