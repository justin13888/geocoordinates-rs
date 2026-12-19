//! Short Plus Codes: a full code with its leading digits left to a reference
//! location.

use super::plus_code::{
    ALPHABET, FINAL_LAT_PRECISION, FINAL_LON_PRECISION, LAT_UNITS, LON_UNITS, PADDING, SEPARATOR,
    SEPARATOR_POSITION, assemble, digits_of, floor_units,
};
use super::{PlusCode, midpoint};
use crate::coord::Coordinate;
use crate::error::{Error, Result};
use crate::grids::require_wgs84;

/// The cell sides a code's first 4, 6 and 8 digits leave, in degrees, with that
/// digit count, smallest first.
const SHORTENINGS: [(f64, usize); 3] = [(0.002_5, 8), (0.05, 6), (1.0, 4)];
/// How far from the code's center the reference may lie, as a share of that
/// side. Half would be the limit; the specification leaves a margin.
const SHORTEN_SAFETY: f64 = 0.3;

/// A validated **short** Plus Code, e.g. `9G8F+6W`: a full code without its
/// first 2, 4, 6 or 8 digits.
///
/// It names a place only next to a reference location, such as the town written
/// after it on an address, so it is a type of its own and has no `decode`:
/// [`ShortPlusCode::recover_nearest`] gives the [`PlusCode`] it stands for. The
/// canonical form is uppercase. It is valid by construction: obtain one from
/// [`PlusCode::shorten`] or the validating [`ShortPlusCode::parse`] (or its sugar
/// `TryFrom<&str>` / `TryFrom<String>` / [`FromStr`](core::str::FromStr));
/// [`Display`](core::fmt::Display) writes the canonical string back. Under the
/// `serde` feature it (de)serializes as that bare string, and deserialization
/// validates the same way.
///
/// ```
/// use geocoordinates::Coordinate;
/// use geocoordinates::grids::{PlusCode, ShortPlusCode};
///
/// let zurich = Coordinate::wgs84(47.4, 8.6)?;
/// let short: ShortPlusCode = "9g8f+6w".parse()?;
/// assert_eq!(short.to_string(), "9G8F+6W");
/// assert_eq!(short.recover_nearest(zurich)?.as_str(), "8FVC9G8F+6W");
/// assert!(ShortPlusCode::try_from("8FVC9G8F+6W").is_err()); // a full code
/// # Ok::<(), geocoordinates::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
pub struct ShortPlusCode(pub(super) String);

impl PlusCode {
    /// The shortest code that still recovers to this one from near `reference`:
    /// 8, 6 or 4 leading digits dropped, as the specification's `shorten` does.
    /// `None` when there is none, because `reference` is 0.3° or more from the
    /// cell's center in latitude or longitude, or because the code is padded
    /// (`8FVC0000+`) and so has no digits to spare.
    ///
    /// The code recovers from anywhere near `reference`, not from that point
    /// alone: the digits dropped are those of a cell more than three times wider
    /// than the larger of the two differences. Unlike the reference
    /// implementations, the longitude difference is taken the short way around,
    /// so a code across the antimeridian from `reference` shortens too, and an
    /// 8-digit code keeps two of its digits, as `+` alone is not a code.
    ///
    /// ```
    /// use geocoordinates::Coordinate;
    /// use geocoordinates::grids::PlusCode;
    ///
    /// let code = PlusCode::parse("8FVC9G8F+6W")?;
    /// let shorten = |lat, lon| code.shorten(Coordinate::wgs84(lat, lon)?);
    /// // From the same street, from across town, and from another country.
    /// assert_eq!(shorten(47.3656, 8.5249)?.unwrap().as_str(), "+6W");
    /// assert_eq!(shorten(47.4, 8.6)?.unwrap().as_str(), "9G8F+6W");
    /// assert_eq!(shorten(52.5, 13.4)?, None);
    /// assert!(code.shorten(Coordinate::gcj02(47.4, 8.6)?).is_err());
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`Error::CrsMismatch`] for a non-WGS-84 `reference`.
    pub fn shorten(&self, reference: Coordinate) -> Result<Option<ShortPlusCode>> {
        require_wgs84(reference)?;
        if self.0.contains(PADDING) {
            return Ok(None);
        }
        let cell = self.cell();
        let lat = (midpoint(cell.south, cell.north) - reference.lat()).abs();
        let lon = (midpoint(cell.west, cell.east) - reference.lon()).abs();
        let offset = lat.max(lon.min(360.0 - lon));
        Ok(SHORTENINGS
            .into_iter()
            .find(|&(side, dropped)| {
                // An 8-digit code keeps two digits: `+` alone is not a code.
                offset < side * SHORTEN_SAFETY && self.0.len() > dropped + 1
            })
            .map(|(_, dropped)| ShortPlusCode(self.0[dropped..].to_string())))
    }
}

impl ShortPlusCode {
    /// Validate and canonicalize (trim, uppercase) a **short** Plus Code.
    ///
    /// `TryFrom<&str>`, `TryFrom<String>`, [`FromStr`](core::str::FromStr), and
    /// serde all route through this.
    ///
    /// ```
    /// use geocoordinates::Error;
    /// use geocoordinates::grids::ShortPlusCode;
    ///
    /// assert_eq!(ShortPlusCode::parse(" 9g8f+6w ")?.as_str(), "9G8F+6W");
    /// assert!(matches!(
    ///     ShortPlusCode::parse("9G8+6W"), // half a pair of digits
    ///     Err(Error::InvalidGridRef { grid: "Plus Code", .. })
    /// ));
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`Error::InvalidGridRef`] for a malformed or full code.
    pub fn parse(s: &str) -> Result<Self> {
        let upper = s.trim().to_ascii_uppercase();
        if is_valid_short(&upper) {
            Ok(Self(upper))
        } else {
            Err(Error::invalid_grid_ref(
                "Plus Code",
                s,
                "is not a short Plus Code",
            ))
        }
    }

    /// The canonical (uppercase) short code.
    ///
    /// ```
    /// use geocoordinates::grids::ShortPlusCode;
    ///
    /// assert_eq!(ShortPlusCode::try_from("9g8f+6w")?.as_str(), "9G8F+6W");
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The full code nearest `reference` that ends in this one, as the
    /// specification's `recoverNearest` finds it: nearest in latitude and in
    /// longitude, each in degrees.
    ///
    /// The answer is the code that was shortened when `reference` is within half
    /// the side of the cell the missing digits name: 10°, 0.5°, 0.025° or
    /// 0.001 25° for 2, 4, 6 or 8 of them. Farther away it is another place with
    /// the same last digits, and nothing in the code can tell.
    ///
    /// ```
    /// use geocoordinates::Coordinate;
    /// use geocoordinates::grids::ShortPlusCode;
    ///
    /// let short = ShortPlusCode::parse("9G8F+6W")?;
    /// let recover = |lat, lon| short.recover_nearest(Coordinate::wgs84(lat, lon)?);
    /// assert_eq!(recover(47.4, 8.6)?.as_str(), "8FVC9G8F+6W"); // Zürich
    /// assert_eq!(recover(52.5, 13.4)?.as_str(), "9F4M9G8F+6W"); // Berlin
    /// assert!(short.recover_nearest(Coordinate::gcj02(47.4, 8.6)?).is_err());
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`Error::CrsMismatch`] for a non-WGS-84 `reference`.
    pub fn recover_nearest(&self, reference: Coordinate) -> Result<PlusCode> {
        require_wgs84(reference)?;
        // `parse` admits a separator at an even position before the eighth.
        let missing = SEPARATOR_POSITION - self.0.find(SEPARATOR).unwrap_or(0);
        // The side of the cell the missing digits name, in 15-digit units.
        let side = |per_degree: i64| 400 * per_degree / 20_i64.pow(missing as u32 / 2);
        let (height, width) = (side(FINAL_LAT_PRECISION), side(FINAL_LON_PRECISION));
        let half = height as f64 / FINAL_LAT_PRECISION as f64 / 2.0;

        // That cell around the reference, by its south-west corner.
        let lat_index = floor_units(reference.lat(), FINAL_LAT_PRECISION) + LAT_UNITS / 2;
        let lon_index = floor_units(reference.lon(), FINAL_LON_PRECISION) + LON_UNITS / 2;
        let south = lat_index.min(LAT_UNITS - 1) / height * height;
        let west = lon_index.rem_euclid(LON_UNITS) / width * width;
        let complete = |south: i64, west: i64| {
            let digits = digits_of(south, west.rem_euclid(LON_UNITS));
            let prefix = assemble(digits, SEPARATOR_POSITION);
            PlusCode(format!("{}{}", &prefix[..missing], self.0))
        };

        // The match in that cell, or in the next one over when that is nearer,
        // without leaving the globe.
        let cell = complete(south, west).cell();
        let lat_step = match midpoint(cell.south, cell.north) {
            lat if reference.lat() + half < lat && south >= height => -height,
            lat if reference.lat() - half > lat && south + height < LAT_UNITS => height,
            _ => 0,
        };
        // 180° is the −180° the index wrapped it to.
        let reference_lon = crate::angle::wrap_longitude(reference.lon());
        let lon_step = match midpoint(cell.west, cell.east) {
            lon if reference_lon + half < lon => -width,
            lon if reference_lon - half > lon => width,
            _ => 0,
        };
        Ok(complete(south + lat_step, west + lon_step))
    }
}

impl TryFrom<&str> for ShortPlusCode {
    type Error = crate::Error;

    /// Validate and canonicalize a **short** Plus Code.
    ///
    /// # Errors
    /// Returns [`crate::Error::InvalidGridRef`] for a malformed or full code.
    fn try_from(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

/// Whether `code` (already uppercased) is a valid **short** Plus Code: whole
/// pairs of digits before the separator, fewer than four, then none or at least
/// two digits, and two digits in all. Only a full code is ever padded.
fn is_valid_short(code: &str) -> bool {
    let Some((before, after)) = code.split_once(SEPARATOR) else {
        return false;
    };
    before.len() < SEPARATOR_POSITION
        && before.len() % 2 == 0
        && after.len() != 1
        && code.len() > 1
        && before
            .bytes()
            .chain(after.bytes())
            .all(|b| ALPHABET.contains(&b))
}

#[cfg(test)]
mod tests;
