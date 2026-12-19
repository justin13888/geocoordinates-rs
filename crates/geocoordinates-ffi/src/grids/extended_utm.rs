//! UTM on the grid of a zone the caller chose.

use geocoordinates as gc;

use super::UtmHemisphere;
use crate::{Coordinate, GeoError};

/// A UTM position in a zone the caller chose, which may lie outside that zone
/// — mirror of [`gc::grids::ExtendedUtm`]. Use it to keep points either side
/// of a zone boundary on one grid, and `Utm` for a position others will read.
///
/// A record crosses the boundary unvalidated; every export that accepts one
/// validates it as [`gc::grids::ExtendedUtm::new`] does: zone `1..=60`, and an
/// easting and northing that decode inside the UTM band, at most 30° of
/// longitude from the zone's central meridian. Call [`extended_utm_validate`]
/// to check a hand-built record up front.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct ExtendedUtm {
    /// The zone whose grid this is, 1–60.
    pub zone: u8,
    /// Hemisphere band.
    pub hemisphere: UtmHemisphere,
    /// Easting in meters (false-easting applied); negative far west of the
    /// zone.
    pub easting_m: f64,
    /// Northing in meters.
    pub northing_m: f64,
}

impl From<gc::grids::ExtendedUtm> for ExtendedUtm {
    fn from(u: gc::grids::ExtendedUtm) -> Self {
        ExtendedUtm {
            zone: u.zone(),
            hemisphere: u.hemisphere().into(),
            easting_m: u.easting_m(),
            northing_m: u.northing_m(),
        }
    }
}
impl TryFrom<ExtendedUtm> for gc::grids::ExtendedUtm {
    type Error = GeoError;

    fn try_from(u: ExtendedUtm) -> Result<Self, GeoError> {
        gc::grids::ExtendedUtm::new(u.zone, u.hemisphere.into(), u.easting_m, u.northing_m)
            .map_err(GeoError::from)
    }
}

/// Geodetic → UTM on the grid of `zone`, whichever zone `coord` belongs to.
///
/// # Errors
/// `GeoError::OutsideDomain` (operation `"UTM"`) outside the 80°S–84°N band or
/// more than 30° of longitude from the zone's central meridian;
/// `GeoError::InvalidValue` (field `zone`) for a zone outside `1..=60`;
/// `GeoError::CrsMismatch` for a non-WGS-84 coordinate; `GeoError::OutOfRange` /
/// `GeoError::InvalidValue` (field `height`) for an invalid coordinate record.
#[uniffi::export]
pub fn extended_utm_from_coordinate(coord: Coordinate, zone: u8) -> Result<ExtendedUtm, GeoError> {
    gc::grids::ExtendedUtm::try_from_coordinate(coord.try_into()?, zone)
        .map(Into::into)
        .map_err(GeoError::from)
}

/// Validate a (possibly hand-built) record as `ExtendedUtm::new` does.
///
/// # Errors
/// `GeoError::InvalidValue` naming the field (`zone`, `easting`, or
/// `northing`) when the record is outside the domain.
#[uniffi::export]
pub fn extended_utm_validate(utm: ExtendedUtm) -> Result<(), GeoError> {
    gc::grids::ExtendedUtm::try_from(utm).map(drop)
}

/// UTM on a chosen zone's grid → geodetic WGS-84 coordinate (within about
/// 10 nm, which is `f64` round-off), the longitude wrapped into `[-180, 180)`.
///
/// # Errors
/// `GeoError::InvalidValue` naming the field (`zone`, `easting`, or
/// `northing`) when the record is outside the domain, as `ExtendedUtm::new`
/// defines it.
#[uniffi::export]
pub fn extended_utm_to_coordinate(utm: ExtendedUtm) -> Result<Coordinate, GeoError> {
    let utm = gc::grids::ExtendedUtm::try_from(utm)?;
    Ok(utm.to_coordinate().into())
}
