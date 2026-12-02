//! The GeoNames `cities1000` gazetteer that `geocoordinates`' `reverse-bundled`
//! feature compiles in, as the bytes of one file in the `geocoordinates` gazetteer
//! format (specified in `geocoordinates::reverse`).
//!
//! This crate holds data, not code: [`CITIES1000`] and the credit line it needs,
//! [`ATTRIBUTION`]. Load it through `geocoordinates::reverse::Gazetteer::bundled`
//! (or `Gazetteer::from_bytes(CITIES1000)`) rather than reading it here.
//!
//! # Licence
//!
//! The data is derived from [GeoNames](https://www.geonames.org/) and licensed
//! under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), so this crate
//! is `CC-BY-4.0`, unlike `geocoordinates` itself (`MIT OR Apache-2.0`). An
//! application that shows places from it must credit GeoNames: show
//! [`ATTRIBUTION`], which is also the credit line stored in the file.
//!
//! ```
//! use geocoordinates_geonames::{ATTRIBUTION, CITIES1000};
//!
//! assert_eq!(&CITIES1000[..4], b"GCGZ");
//! assert!(ATTRIBUTION.contains("CC BY 4.0"));
//! ```

/// GeoNames `cities1000` of 2026-11-03 (places of 1,000 or more people and
/// administrative seats, 171,703 of them) without alternate names, in the
/// `geocoordinates` gazetteer format, version 1: 6,043,248 bytes.
///
/// `crates/geocoordinates-gazetteer` in this crate's repository wrote it; the
/// SHA-256 of the bytes is pinned in `data/geonames-cities1000.gaz.sha256`, and
/// the repository's `mise run geonames-check` fails when the two differ.
///
/// ```
/// use geocoordinates_geonames::CITIES1000;
///
/// assert_eq!(CITIES1000.len(), 6_043_248);
/// assert_eq!(&CITIES1000[..4], b"GCGZ");
/// ```
pub static CITIES1000: &[u8] = include_bytes!("../data/geonames-cities1000.gaz");

/// The attribution GeoNames' CC BY 4.0 licence asks for, naming the change made.
/// It is the credit line stored in [`CITIES1000`], which
/// `geocoordinates::reverse::Gazetteer::attribution` returns.
///
/// ```
/// use geocoordinates_geonames::ATTRIBUTION;
///
/// assert!(ATTRIBUTION.starts_with("Contains data from GeoNames"));
/// ```
pub const ATTRIBUTION: &str = "Contains data from GeoNames (https://www.geonames.org/), \
    licensed under CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/). \
    Filtered and converted to the geocoordinates gazetteer format.";

#[cfg(test)]
mod tests {
    use super::{ATTRIBUTION, CITIES1000};

    #[test]
    fn attribution_is_the_one_the_writer_stamps() {
        assert_eq!(ATTRIBUTION, geocoordinates_gazetteer::GEONAMES_ATTRIBUTION);
    }

    #[test]
    fn the_file_carries_the_attribution() {
        let needle = ATTRIBUTION.as_bytes();
        assert!(CITIES1000.windows(needle.len()).any(|w| w == needle));
    }

    #[test]
    fn the_file_is_format_version_1() {
        assert_eq!(&CITIES1000[..4], &geocoordinates_gazetteer::MAGIC);
        assert_eq!(
            u16::from_le_bytes([CITIES1000[4], CITIES1000[5]]),
            geocoordinates_gazetteer::VERSION
        );
    }
}
