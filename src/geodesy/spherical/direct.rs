//! Great-circle bearings and the points along a great circle, on the mean
//! sphere: the spherical forms of [`initial_bearing`](super::super::initial_bearing),
//! [`destination`](super::super::destination), [`midpoint`](super::super::midpoint)
//! and [`intermediate`](super::super::intermediate).

use super::{MEAN_EARTH_RADIUS_M, angular_distance_rad, heading, n_vector, spherical_bearing_rad};
use crate::angle::normalize_degrees;
use crate::coord::{Coordinate, LatLon};
use crate::error::{Error, Result};
use crate::geodesy::ellipsoid::ellipsoid_of;
use crate::geodesy::geodesic::{
    finish, validate_bearing_and_distance, validate_fraction, validate_pair,
};
use crate::units::Length;

/// Two positions closer than this many radians (about 6 nm) are one place,
/// which has no bearing. Rounding leaves the same place written two ways (180°
/// and −180°, or a pole at two longitudes) a few 1e-16 rad apart.
const COINCIDENT_RAD: f64 = 1e-15;

/// Initial bearing of the great circle from `a` to `b` on the mean sphere, in
/// degrees `[0, 360)`. Approximate: cheaper than the ellipsoidal
/// [`initial_bearing`](crate::geodesy::initial_bearing), which is exact.
///
/// **Error bound.** Over a global 5° grid of pairs the difference from the
/// WGS-84 geodesic's bearing stays under 0.2° while the points are less than
/// 120° of arc apart. It grows without limit towards antipodal points, where the
/// shortest path on the sphere and the one on the ellipsoid leave in unrelated
/// directions.
///
/// Like every measurement on the sphere it accepts any shared CRS and takes
/// the latitudes and longitudes as given. From a pole the bearing is taken
/// against the meridian of `a`'s longitude (see the
/// [module docs](crate::geodesy)). Between exactly antipodal points every
/// bearing leads to `b`, and one of them is returned.
///
/// # Errors
///
/// [`Error::CrsMismatch`] when the two CRSs differ, and
/// [`Error::InvalidValue`] (`field: "points"`) when `a` and `b` are the same
/// place (within about 6 nm), which has no bearing.
///
/// ```
/// use geocoordinates::{Coordinate, Error, geodesy::initial_bearing_spherical};
///
/// let paris = Coordinate::wgs84(48.8566, 2.3522)?;
/// let tokyo = Coordinate::wgs84(35.6762, 139.6503)?;
/// assert!((initial_bearing_spherical(paris, tokyo)? - 33.47).abs() < 0.01);
/// assert!(matches!(
///     initial_bearing_spherical(paris, paris),
///     Err(Error::InvalidValue { field: "points", .. })
/// ));
/// # Ok::<(), geocoordinates::Error>(())
/// ```
pub fn initial_bearing_spherical(a: impl LatLon, b: impl LatLon) -> Result<f64> {
    validate_pair(a, b)?;
    if angular_distance_rad(a, b) < COINCIDENT_RAD {
        return Err(Error::InvalidValue {
            field: "points",
            detail: "coincident points have no bearing".into(),
        });
    }
    Ok(normalize_degrees(spherical_bearing_rad(a, b).to_degrees()))
}

/// The point reached from `start` by traveling `distance` along the great
/// circle that leaves on `bearing_deg`, on the mean sphere. Returns a
/// coordinate in `start.crs()` with no height. Approximate: cheaper than the
/// ellipsoidal [`destination`](crate::geodesy::destination), which is exact.
///
/// **Error bound.** Over a global 5° grid of starts and bearings, and distances
/// up to half way round the Earth, the point lies within 0.56% of `distance`
/// from the WGS-84 geodesic's.
///
/// # Errors
///
/// As for [`destination`](crate::geodesy::destination): [`Error::CrsMismatch`]
/// when `start` is GCJ-02 or BD-09, and [`Error::InvalidValue`] naming
/// `"bearing_deg"` for a non-finite bearing, and `"distance"` for a non-finite
/// or negative distance.
///
/// ```
/// use geocoordinates::{Coordinate, Error, Length, geodesy::destination_spherical};
///
/// // One degree of the mean sphere, north from the equator.
/// let start = Coordinate::wgs84(0.0, 25.0)?;
/// let north = destination_spherical(start, 0.0, Length::from_meters(111_195.080_233))?;
/// assert!((north.lat() - 1.0).abs() < 1e-9 && (north.lon() - 25.0).abs() < 1e-9);
/// assert!(matches!(
///     destination_spherical(start, 0.0, Length::from_meters(-1.0)),
///     Err(Error::InvalidValue { field: "distance", .. })
/// ));
/// # Ok::<(), geocoordinates::Error>(())
/// ```
pub fn destination_spherical(
    start: Coordinate,
    bearing_deg: f64,
    distance: Length,
) -> Result<Coordinate> {
    ellipsoid_of(start.crs())?;
    validate_bearing_and_distance(bearing_deg, distance)?;
    travel(start, bearing_deg, distance.meters() / MEAN_EARTH_RADIUS_M)
}

/// The midpoint of the great circle from `a` to `b` on the mean sphere.
/// Returns a coordinate in their shared CRS with no height. Approximate, as
/// [`intermediate_spherical`] is; the ellipsoidal form is
/// [`midpoint`](crate::geodesy::midpoint).
///
/// # Errors
///
/// As for [`intermediate_spherical`].
///
/// ```
/// use geocoordinates::{Coordinate, Crs, Error, geodesy::midpoint_spherical};
///
/// // The shorter way round, across the antimeridian.
/// let m = midpoint_spherical(Coordinate::wgs84(0.0, 170.0)?, Coordinate::wgs84(0.0, -170.0)?)?;
/// assert!((m.lon().abs() - 180.0).abs() < 1e-9);
/// let gcj = Coordinate::new(35.0, 139.0, Crs::Gcj02)?;
/// assert!(matches!(midpoint_spherical(gcj, gcj), Err(Error::CrsMismatch { .. })));
/// # Ok::<(), geocoordinates::Error>(())
/// ```
pub fn midpoint_spherical(a: Coordinate, b: Coordinate) -> Result<Coordinate> {
    intermediate_spherical(a, b, 0.5)
}

/// The point a `fraction` (0.0 → `a`, 1.0 → `b`) of the way along the great
/// circle from `a` to `b` on the mean sphere. Returns a coordinate in their
/// shared CRS with no height. Approximate: cheaper than the ellipsoidal
/// [`intermediate`](crate::geodesy::intermediate), which is exact.
///
/// **Error bound.** Over a global 5° grid of pairs less than 120° of arc apart
/// the point lies within 0.2% of the distance between them from the WGS-84
/// geodesic's.
/// Both ends are exact (to `f64` round-off), and the error grows without limit
/// towards antipodal points, where the two paths part. Exactly antipodal
/// points are joined by every great circle through them: the point is on the
/// one that leaves on [`initial_bearing_spherical`].
///
/// # Errors
///
/// [`Error::CrsMismatch`] when the CRSs differ or are GCJ-02 / BD-09, and
/// [`Error::InvalidValue`] (`field: "fraction"`) when `fraction` is not finite
/// or not in `[0, 1]`.
///
/// ```
/// use geocoordinates::{Coordinate, Error, geodesy::intermediate_spherical};
///
/// // A quarter of the way along the equator from 0° to 40° E.
/// let (a, b) = (Coordinate::wgs84(0.0, 0.0)?, Coordinate::wgs84(0.0, 40.0)?);
/// let p = intermediate_spherical(a, b, 0.25)?;
/// assert!(p.lat().abs() < 1e-9 && (p.lon() - 10.0).abs() < 1e-9);
/// assert!(matches!(
///     intermediate_spherical(a, b, 1.5),
///     Err(Error::InvalidValue { field: "fraction", .. })
/// ));
/// # Ok::<(), geocoordinates::Error>(())
/// ```
pub fn intermediate_spherical(a: Coordinate, b: Coordinate, fraction: f64) -> Result<Coordinate> {
    validate_pair(a, b)?;
    ellipsoid_of(a.crs())?;
    validate_fraction(fraction)?;
    // Leaving on the bearing, rather than weighting the two ends by sines,
    // needs no special case for coincident or antipodal ends.
    travel(
        a,
        spherical_bearing_rad(a, b).to_degrees(),
        fraction * angular_distance_rad(a, b),
    )
}

/// The point `angle` radians along the great circle that leaves `start` on
/// `bearing_deg`.
fn travel(start: Coordinate, bearing_deg: f64, angle: f64) -> Result<Coordinate> {
    let (p, d) = (n_vector(start), heading(start, bearing_deg));
    let (sin, cos) = libm::sincos(angle);
    let x = [0, 1, 2].map(|k| p[k] * cos + d[k] * sin);
    finish(
        libm::atan2(x[2], libm::hypot(x[0], x[1])).to_degrees(),
        libm::atan2(x[1], x[0]).to_degrees(),
        start.crs(),
    )
}

#[cfg(test)]
mod tests;
