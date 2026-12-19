//! Great-circle bearings and positions on the mean sphere: cheaper than, and
//! approximate beside, the ellipsoidal functions they are named after.

use geocoordinates as gc;

use crate::{Coordinate, GeoError};

/// Initial bearing of the great circle from `a` to `b` on the mean sphere, in
/// degrees `[0, 360)` — the FFI form of the core
/// `geodesy::initial_bearing_spherical`. Approximate: within 0.2° of
/// `initial_bearing_deg` for points less than 120° of arc apart, and further
/// off towards antipodal ones. From a pole the bearing follows the meridian of
/// `a`'s own longitude.
///
/// # Errors
/// `GeoError::CrsMismatch` when the coordinates are in different reference
/// systems; `GeoError::InvalidValue` (field `points`) when `a` and `b` are the
/// same place, which has no bearing; `GeoError::OutOfRange` /
/// `GeoError::InvalidValue` for an invalid coordinate record.
#[uniffi::export]
pub fn initial_bearing_spherical_deg(a: Coordinate, b: Coordinate) -> Result<f64, GeoError> {
    let (a, b): (gc::Coordinate, gc::Coordinate) = (a.try_into()?, b.try_into()?);
    gc::geodesy::initial_bearing_spherical(a, b).map_err(Into::into)
}

/// The point reached from `start` along the great circle that leaves on
/// `bearing_deg`, after `distance_m` meters on the mean sphere; the result
/// keeps the CRS of `start` and has no height. Approximate: within 0.56% of
/// `distance_m` from `destination`.
///
/// # Errors
/// `GeoError::CrsMismatch` for a GCJ-02 / BD-09 start;
/// `GeoError::InvalidValue` for a non-finite bearing (field `bearing_deg`) or a
/// non-finite or negative distance (field `distance`); `GeoError::OutOfRange`
/// / `GeoError::InvalidValue` for an invalid coordinate record.
#[uniffi::export]
pub fn destination_spherical(
    start: Coordinate,
    bearing_deg: f64,
    distance_m: f64,
) -> Result<Coordinate, GeoError> {
    gc::geodesy::destination_spherical(
        start.try_into()?,
        bearing_deg,
        gc::Length::from_meters(distance_m),
    )
    .map(Into::into)
    .map_err(Into::into)
}

/// The midpoint of the great circle from `a` to `b` on the mean sphere (their
/// shared CRS kept, with no height). Approximate, as
/// [`intermediate_spherical`] is.
///
/// # Errors
/// `GeoError::CrsMismatch` when the coordinates are in different reference
/// systems, or are GCJ-02 / BD-09; `GeoError::OutOfRange` /
/// `GeoError::InvalidValue` for an invalid coordinate record.
#[uniffi::export]
pub fn midpoint_spherical(a: Coordinate, b: Coordinate) -> Result<Coordinate, GeoError> {
    let (a, b): (gc::Coordinate, gc::Coordinate) = (a.try_into()?, b.try_into()?);
    gc::geodesy::midpoint_spherical(a, b)
        .map(Into::into)
        .map_err(Into::into)
}

/// The point a `fraction` (0.0 → `a`, 1.0 → `b`) of the way along the great
/// circle from `a` to `b` on the mean sphere (their shared CRS kept, with no
/// height). Approximate: for points less than 120° of arc apart, within 0.2% of
/// the distance between them from `intermediate`.
///
/// # Errors
/// As [`midpoint_spherical`], and `GeoError::InvalidValue` (field `fraction`)
/// when `fraction` is not finite or not in `[0, 1]`.
#[uniffi::export]
pub fn intermediate_spherical(
    a: Coordinate,
    b: Coordinate,
    fraction: f64,
) -> Result<Coordinate, GeoError> {
    let (a, b): (gc::Coordinate, gc::Coordinate) = (a.try_into()?, b.try_into()?);
    gc::geodesy::intermediate_spherical(a, b, fraction)
        .map(Into::into)
        .map_err(Into::into)
}
