//! UTM in a zone the caller chose, rather than the one a point belongs to.

use super::{
    UtmHemisphere, central_meridian, check_band, check_northing, check_range, check_zone,
    outside_utm, project, snap, snap_latitude, unproject,
};
use crate::coord::{Coordinate, Crs};
use crate::error::{Error, Result};
use crate::grids::require_wgs84;

/// How far from its zone's central meridian, in degrees, an [`ExtendedUtm`]
/// position may lie: five zones either way.
const MAX_OFFSET_DEG: f64 = 30.0;
/// Grid eastings wider than the image of [`MAX_OFFSET_DEG`] (which reaches
/// about 3 500 km either side of the false easting, on the equator).
const EASTINGS: (f64, f64) = (-3_100_000.0, 4_100_000.0);

/// A UTM position in a zone the caller chose, which may lie outside that zone.
///
/// Work that crosses a zone boundary (a survey, a map sheet, distances between
/// points a few kilometers apart) needs every point on one grid. [`Utm`]
/// always projects a point in the zone it belongs to, and so accepts only
/// positions inside that zone; this type projects it in the zone it is given,
/// up to 30° of longitude from that zone's central meridian. Use [`Utm`] for a
/// position others will read: an easting outside the zone is valid only beside
/// the zone it was made with.
///
/// The projection is the one [`Utm`] uses, and as accurate (within 10 nm of
/// GeographicLib's exact transverse Mercator) throughout the 30°. Away from the
/// zone the grid itself stretches, though: the scale factor is 0.9996 on the
/// central meridian, 1.0010 at 3° from it on the equator, 1.0051 at 6° and
/// 1.16 at 30°.
///
/// Valid by construction — build one with [`ExtendedUtm::new`] or
/// [`ExtendedUtm::try_from_coordinate`].
///
/// ```
/// use geocoordinates::Coordinate;
/// use geocoordinates::grids::{ExtendedUtm, Utm};
///
/// // Two points either side of 12°E, the edge between zones 32 and 33.
/// let west = Coordinate::wgs84(48.0, 11.99)?;
/// let east = Coordinate::wgs84(48.0, 12.01)?;
/// assert_eq!(Utm::zone_for(east)?, 33);
/// // On zone 32's grid both, their eastings are comparable: about 1.5 km apart.
/// let (w, e) = (
///     ExtendedUtm::try_from_coordinate(west, 32)?,
///     ExtendedUtm::try_from_coordinate(east, 32)?,
/// );
/// assert!((e.easting_m() - w.easting_m() - 1_492.4).abs() < 1.0);
/// # Ok::<(), geocoordinates::Error>(())
/// ```
///
/// [`Utm`]: super::Utm
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "ExtendedUtmRecord"))]
pub struct ExtendedUtm {
    zone: u8,
    hemisphere: UtmHemisphere,
    easting: f64,
    northing: f64,
}

/// Unvalidated serde shape of [`ExtendedUtm`]; deserialization goes through
/// [`ExtendedUtm::new`].
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
struct ExtendedUtmRecord {
    zone: u8,
    hemisphere: UtmHemisphere,
    easting: f64,
    northing: f64,
}

#[cfg(feature = "serde")]
impl TryFrom<ExtendedUtmRecord> for ExtendedUtm {
    type Error = Error;

    fn try_from(r: ExtendedUtmRecord) -> Result<Self> {
        ExtendedUtm::new(r.zone, r.hemisphere, r.easting, r.northing)
    }
}

impl ExtendedUtm {
    /// Build a position from its parts, accepting only the forward image: one
    /// [`ExtendedUtm::try_from_coordinate`] can produce.
    ///
    /// ```
    /// use geocoordinates::Error;
    /// use geocoordinates::grids::{ExtendedUtm, Utm, UtmHemisphere::North};
    ///
    /// // At 48°N, 950 km easting is 6° east of zone 32's central meridian.
    /// let utm = ExtendedUtm::new(32, North, 950_000.0, 5_340_000.0)?;
    /// assert!((utm.to_coordinate().lon() - 15.0).abs() < 0.1);
    /// assert!(Utm::new(32, North, 950_000.0, 5_340_000.0).is_err());
    /// let err = ExtendedUtm::new(32, North, 4_050_000.0, 0.0); // past 30°
    /// assert!(matches!(err, Err(Error::InvalidValue { field: "easting", .. })));
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    ///
    /// # Errors
    /// [`Error::InvalidValue`] naming the offending field: `"zone"` outside
    /// `1..=60`; `"northing"` past the pole, or decoding to a latitude outside
    /// the hemisphere's part of the UTM band (`[0, 84)` north, `[-80, 0)`
    /// south); `"easting"` decoding more than 30° from the central meridian.
    /// A decoded point within about 0.1 mm of the image counts as inside it.
    /// NaN and the infinities are rejected.
    pub fn new(zone: u8, hemisphere: UtmHemisphere, easting: f64, northing: f64) -> Result<Self> {
        check_zone(zone)?;
        check_range("easting", easting, EASTINGS.0, EASTINGS.1)?;
        check_northing(hemisphere, northing)?;
        let utm = ExtendedUtm {
            zone,
            hemisphere,
            easting,
            northing,
        };
        match utm.image() {
            Ok(_) => Ok(utm),
            Err(field) => Err(Error::InvalidValue {
                field,
                detail: format!(
                    "{easting} m E, {northing} m N lies outside the UTM band, or more than \
                     {MAX_OFFSET_DEG}° from the central meridian of zone {zone} {hemisphere:?}"
                ),
            }),
        }
    }

    /// The zone whose grid this is, `1..=60`.
    ///
    /// ```
    /// use geocoordinates::Coordinate;
    /// use geocoordinates::grids::ExtendedUtm;
    ///
    /// let utm = ExtendedUtm::try_from_coordinate(Coordinate::wgs84(48.0, 12.5)?, 32)?;
    /// assert_eq!(utm.zone(), 32); // the point itself is in zone 33
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    #[must_use]
    pub fn zone(self) -> u8 {
        self.zone
    }

    /// Hemisphere band.
    ///
    /// ```
    /// use geocoordinates::Coordinate;
    /// use geocoordinates::grids::{ExtendedUtm, UtmHemisphere};
    ///
    /// let utm = ExtendedUtm::try_from_coordinate(Coordinate::wgs84(-33.9, 151.2)?, 55)?;
    /// assert_eq!(utm.hemisphere(), UtmHemisphere::South);
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    #[must_use]
    pub fn hemisphere(self) -> UtmHemisphere {
        self.hemisphere
    }

    /// Easting in meters (500 000 m false easting applied); negative far west
    /// of the zone.
    ///
    /// ```
    /// use geocoordinates::Coordinate;
    /// use geocoordinates::grids::ExtendedUtm;
    ///
    /// // 6° west of zone 32's central meridian, on the equator.
    /// let utm = ExtendedUtm::try_from_coordinate(Coordinate::wgs84(0.0, 3.0)?, 32)?;
    /// assert!((utm.easting_m() + 168_881.69).abs() < 0.01);
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    #[must_use]
    pub fn easting_m(self) -> f64 {
        self.easting
    }

    /// Northing in meters (10 000 000 m false northing applied in the south).
    ///
    /// ```
    /// use geocoordinates::Coordinate;
    /// use geocoordinates::grids::ExtendedUtm;
    ///
    /// let utm = ExtendedUtm::try_from_coordinate(Coordinate::wgs84(0.0, 3.0)?, 32)?;
    /// assert_eq!(utm.northing_m(), 0.0);
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    #[must_use]
    pub fn northing_m(self) -> f64 {
        self.northing
    }

    /// Geodetic WGS-84 → UTM on the grid of `zone`, whichever zone `coord`
    /// belongs to.
    ///
    /// ```
    /// use geocoordinates::grids::{ExtendedUtm, Utm};
    /// use geocoordinates::{Coordinate, Error};
    ///
    /// let nyc = Coordinate::wgs84(40.7128, -74.006)?;
    /// // In its own zone the position is `Utm`'s.
    /// let (own, utm) = (ExtendedUtm::try_from_coordinate(nyc, 18)?, Utm::try_from_coordinate(nyc)?);
    /// assert_eq!((own.easting_m(), own.northing_m()), (utm.easting_m(), utm.northing_m()));
    /// // Zone 40 is on the other side of the world.
    /// let far = ExtendedUtm::try_from_coordinate(nyc, 40);
    /// assert!(matches!(far, Err(Error::OutsideDomain { operation: "UTM", .. })));
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    ///
    /// # Errors
    /// [`Error::CrsMismatch`] for a non-WGS-84 coordinate;
    /// [`Error::InvalidValue`] (field `"zone"`) for a zone outside `1..=60`;
    /// [`Error::OutsideDomain`] (operation `"UTM"`) for a latitude outside the
    /// UTM band `[-80, 84)`, or a longitude more than 30° from the zone's
    /// central meridian.
    pub fn try_from_coordinate(coord: Coordinate, zone: u8) -> Result<Self> {
        require_wgs84(coord)?;
        check_zone(zone)?;
        check_band(coord)?;
        let d_lon = half_turn(coord.lon() - central_meridian(zone));
        if d_lon.abs() > MAX_OFFSET_DEG {
            return Err(outside_utm(coord));
        }
        let (hemisphere, easting, northing) = project(coord.lat(), d_lon);
        Ok(ExtendedUtm {
            zone,
            hemisphere,
            easting,
            northing,
        })
    }

    /// UTM → geodetic WGS-84 coordinate, within about 10 nm, which is `f64`
    /// round-off. Infallible: the domain was validated at construction. The
    /// longitude is wrapped into `[-180, 180)`.
    ///
    /// ```
    /// use geocoordinates::Coordinate;
    /// use geocoordinates::grids::ExtendedUtm;
    ///
    /// // Across the antimeridian, on zone 60's grid.
    /// let fiji = Coordinate::wgs84(-17.0, -179.5)?;
    /// let back = ExtendedUtm::try_from_coordinate(fiji, 60)?.to_coordinate();
    /// assert!((back.lat() + 17.0).abs() < 1e-12 && (back.lon() + 179.5).abs() < 1e-12);
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    #[must_use]
    pub fn to_coordinate(self) -> Coordinate {
        let (lat, d_lon) = self
            .image()
            .unwrap_or_else(|_| unproject(self.hemisphere, self.easting, self.northing));
        let lon = half_turn(central_meridian(self.zone) + d_lon);
        Coordinate::from_valid(lat, lon, None, Crs::Wgs84)
    }

    /// The latitude and offset from the central meridian this decodes to, or
    /// the field to blame where either lies outside the domain. As for
    /// [`Utm`](super::Utm), a hair across an edge counts as on it.
    fn image(self) -> core::result::Result<(f64, f64), &'static str> {
        let (lat, d_lon) = unproject(self.hemisphere, self.easting, self.northing);
        Ok((
            snap_latitude(self.hemisphere, lat).ok_or("northing")?,
            snap(d_lon, -MAX_OFFSET_DEG, MAX_OFFSET_DEG).ok_or("easting")?,
        ))
    }
}

/// `deg` in `[-180, 180)`, from within a turn of it. A value already there is
/// untouched, where [`wrap_longitude`](crate::angle::wrap_longitude) rounds a
/// small negative one.
fn half_turn(deg: f64) -> f64 {
    if deg >= 180.0 {
        deg - 360.0
    } else if deg < -180.0 {
        deg + 360.0
    } else {
        deg
    }
}

#[cfg(test)]
mod tests;
