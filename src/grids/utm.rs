//! UTM (Universal Transverse Mercator) and UPS (Universal Polar Stereographic).
//!
//! Both projections are deterministic and invertible to within about 10
//! nanometers, so they return bare types rather than [`Approx`](crate::Approx)
//! — but they are **not** exact.
//!
//! [`Utm`] and [`Ups`] are valid by construction: [`Utm::new`] / [`Ups::new`]
//! accept only the **forward image** — a grid position some point projects
//! to — so every value decodes ([`Utm::to_coordinate`], [`Ups::to_coordinate`],
//! infallible) to a point whose forward projection gives the same zone and
//! hemisphere back, at the same easting and northing to well under a
//! millimeter. The lat/lon → grid direction can fail (UTM is undefined at the
//! poles, where UPS is used instead), so it returns [`Result`] with
//! [`Error::OutsideDomain`].
//!
//! The transverse Mercator forward/inverse use the Karney–Krüger `n`-series
//! truncated at 6th order, whose truncation error is below `f64` round-off
//! throughout a UTM zone: easting, northing and the decoded position are
//! within 10 nm of GeographicLib's exact transverse Mercator (5 nm at worst,
//! 0.5 nm at the median, over 40 000 random points). The UPS forward is the closed-form
//! conformal polar stereographic projection; its inverse recovers latitude
//! from the conformal latitude with a 6th-order series of the same family, and
//! is within 10 nm of GeographicLib too (2 nm at worst over as many points).

use crate::angle::{clamp_latitude, wrap_longitude};
use crate::coord::{Coordinate, Crs};
use crate::error::{Error, Result};
use crate::geodesy::Ellipsoid;
use crate::geodesy::series::KrugerSeries;
use crate::grids::require_wgs84;

mod extended;
mod ups;

pub use extended::ExtendedUtm;
pub(crate) use ups::UPS_K0;
pub use ups::Ups;

/// UTM scale factor on the central meridian — the minimum point scale factor
/// anywhere in the projection (k grows away from the central meridian).
pub(crate) const K0: f64 = 0.9996;
/// UTM false easting (meters).
const FALSE_EASTING: f64 = 500_000.0;
/// UTM false northing applied in the southern hemisphere (meters).
pub(crate) const FALSE_NORTHING_SOUTH: f64 = 10_000_000.0;

// --- WGS-84 transverse Mercator (Karney–Krüger n-series) constants ---
const A_AXIS: f64 = Ellipsoid::WGS84.semi_major().meters();
const F: f64 = Ellipsoid::WGS84.flattening();
/// The WGS-84 Krüger series (α, β, δ, rectifying radius), shared with the
/// ellipsoidal rhumb lines.
const SERIES: KrugerSeries = KrugerSeries::WGS84;
/// Rectifying radius `A`, in meters.
const RECT_A: f64 = SERIES.rect_a;

/// Smallest valid UTM easting (meters).
const MIN_EASTING: f64 = 100_000.0;
/// Largest valid UTM easting (meters).
const MAX_EASTING: f64 = 900_000.0;
/// Grid northing of the pole measured from the equator: the quarter meridian
/// `A·π/2` scaled by `K0` (≈ 9 997 964.94 m). A northern northing beyond it (or
/// a southern one below `FALSE_NORTHING_SOUTH` minus it) would fold over the
/// pole onto the far meridian.
const POLE_NORTHING: f64 = K0 * RECT_A * core::f64::consts::FRAC_PI_2;

/// Degrees by which a decoded point may lie outside a projection's forward
/// image and still count as inside it (≈ 0.1 mm of latitude): the inverse and
/// forward series disagree by nanometers, so the projection of a point on an
/// image edge (80°S, a zone meridian, the 84°N cap) can decode a hair across
/// it. Such a value is accepted, and decoding moves it onto the edge.
const IMAGE_SLACK_DEG: f64 = 1e-9;

/// The largest `f64` below `x` (`f64::next_down` needs Rust 1.86; MSRV is
/// 1.85). `x` is finite.
fn below(x: f64) -> f64 {
    if x > 0.0 {
        f64::from_bits(x.to_bits() - 1)
    } else if x < 0.0 {
        f64::from_bits(x.to_bits() + 1)
    } else {
        -f64::from_bits(1)
    }
}

/// `v` clamped into `lo..=hi`, or `None` where it lies more than
/// [`IMAGE_SLACK_DEG`] outside.
fn snap(v: f64, lo: f64, hi: f64) -> Option<f64> {
    (lo - IMAGE_SLACK_DEG..=hi + IMAGE_SLACK_DEG)
        .contains(&v)
        .then(|| v.clamp(lo, hi))
}

/// The latitude of the hemisphere's part of the UTM band, `[0, 84)` (north) or
/// `[-80, 0)` (south), that a decoded `lat` stands for, or `None` where it
/// lies more than [`IMAGE_SLACK_DEG`] outside.
fn snap_latitude(hemisphere: UtmHemisphere, lat: f64) -> Option<f64> {
    match hemisphere {
        UtmHemisphere::North => snap(lat, 0.0, below(84.0)),
        UtmHemisphere::South => snap(lat, -80.0, below(0.0)),
    }
}

/// The point of `zone`'s forward image in `hemisphere` that a decoded
/// `(lat, lon)` stands for — `lon` unwrapped, the zone's central meridian
/// plus the inverse's offset — or the [`Utm`] field to blame where it lies more than
/// [`IMAGE_SLACK_DEG`] outside: `"northing"` for a latitude outside the
/// hemisphere's part of the UTM band, `"easting"` for a longitude outside the
/// zone. The image is what [`Utm::try_from_coordinate`] produces: latitudes
/// `[0, 84)` (north) or `[-80, 0)` (south), and the longitudes
/// [`zone_span`] gives at that latitude.
fn utm_image(
    zone: u8,
    hemisphere: UtmHemisphere,
    lat: f64,
    lon: f64,
) -> core::result::Result<(f64, f64), &'static str> {
    let lat = snap_latitude(hemisphere, lat).ok_or("northing")?;
    // The Norway and Svalbard bands change a zone's span at 56°, 64° and
    // 72°N, so a latitude within the slack of one may need the far side.
    let edges = [56.0, 64.0, 72.0]
        .into_iter()
        .filter(|e: &f64| (lat - e).abs() <= IMAGE_SLACK_DEG)
        .flat_map(|e| [e, below(e)]);
    core::iter::once(lat)
        .chain(edges)
        .find_map(|lat| {
            let (west, east) = zone_span(zone, lat)?;
            Some((lat, snap(lon, west, below(east))?))
        })
        .ok_or("easting")
}

/// Northern or southern hemisphere of a [`Utm`] or [`Ups`] coordinate.
///
/// Distinct from [`angle::Hemisphere`](crate::angle::Hemisphere), which names
/// one of four cardinal directions on a single angle.
///
/// ```
/// use geocoordinates::Coordinate;
/// use geocoordinates::grids::{Utm, UtmHemisphere};
///
/// let sydney = Utm::try_from_coordinate(Coordinate::wgs84(-33.8688, 151.2093)?)?;
/// assert_eq!(sydney.hemisphere(), UtmHemisphere::South);
/// # Ok::<(), geocoordinates::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum UtmHemisphere {
    /// Northern hemisphere.
    North,
    /// Southern hemisphere.
    South,
}

/// A UTM coordinate: zone, hemisphere, easting, and northing.
///
/// Valid by construction — build one with [`Utm::new`] or
/// [`Utm::try_from_coordinate`]. The domain is the forward image: zone
/// `1..=60`, and an easting and northing that decode to a point the forward
/// projection assigns to that zone and hemisphere (80°S–84°N, inside the
/// zone's longitudes, the Norway and Svalbard exceptions included).
///
/// ```
/// use geocoordinates::Coordinate;
/// use geocoordinates::grids::Utm;
///
/// let nyc = Coordinate::wgs84(40.7128, -74.006)?;
/// let back = Utm::try_from_coordinate(nyc)?.to_coordinate();
/// assert!((back.lat() - 40.7128).abs() < 1e-9 && (back.lon() + 74.006).abs() < 1e-9);
/// # Ok::<(), geocoordinates::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "UtmRecord"))]
pub struct Utm {
    zone: u8,
    hemisphere: UtmHemisphere,
    easting: f64,
    northing: f64,
}

/// Unvalidated serde shape of [`Utm`]; deserialization goes through
/// [`Utm::new`].
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
struct UtmRecord {
    zone: u8,
    hemisphere: UtmHemisphere,
    easting: f64,
    northing: f64,
}

#[cfg(feature = "serde")]
impl TryFrom<UtmRecord> for Utm {
    type Error = Error;

    fn try_from(r: UtmRecord) -> Result<Self> {
        Utm::new(r.zone, r.hemisphere, r.easting, r.northing)
    }
}

/// `InvalidValue` for `field` unless `value` lies in `lo..=hi` (which also
/// rejects NaN and the infinities).
fn check_range(field: &'static str, value: f64, lo: f64, hi: f64) -> Result<()> {
    if (lo..=hi).contains(&value) {
        Ok(())
    } else {
        Err(Error::InvalidValue {
            field,
            detail: format!("{value} is outside {lo}..={hi} m"),
        })
    }
}

/// `InvalidValue` for `"northing"` unless it lies between the equator and the
/// hemisphere's pole.
fn check_northing(hemisphere: UtmHemisphere, northing: f64) -> Result<()> {
    let (lo, hi) = match hemisphere {
        UtmHemisphere::North => (0.0, POLE_NORTHING),
        UtmHemisphere::South => (FALSE_NORTHING_SOUTH - POLE_NORTHING, FALSE_NORTHING_SOUTH),
    };
    check_range("northing", northing, lo, hi)
}

/// `InvalidValue { field: "zone" }` unless `zone` is in `1..=60`.
fn check_zone(zone: u8) -> Result<()> {
    if (1..=60).contains(&zone) {
        Ok(())
    } else {
        Err(Error::InvalidValue {
            field: "zone",
            detail: format!("UTM zone {zone} is outside 1..=60"),
        })
    }
}

/// `OutsideDomain { operation: "UTM" }` unless the latitude is in the UTM band.
fn check_band(coord: Coordinate) -> Result<()> {
    if (-80.0..84.0).contains(&coord.lat()) {
        Ok(())
    } else {
        Err(outside_utm(coord))
    }
}

/// [`Error::OutsideDomain`] for a point UTM does not cover.
fn outside_utm(coord: Coordinate) -> Error {
    Error::OutsideDomain {
        operation: "UTM",
        lat: coord.lat(),
        lon: coord.lon(),
    }
}

/// [`Utm::zone_for`] on a latitude already inside the UTM band.
fn zone_in_band(lat: f64, lon: f64) -> u8 {
    // `lon + 180.0` rounds, and a longitude a few ulps west of a zone
    // meridian can round up onto it, naming the zone east of the point; check
    // the index against the meridian itself, so this agrees with
    // `zone_span` on which side of every meridian the longitude lies.
    // (Rounding never goes the other way: at or east of a meridian the sum is
    // at or above the meridian's exact sum.)
    let mut idx = ((lon + 180.0) / 6.0).floor() as i32;
    if lon < -180.0 + 6.0 * f64::from(idx) {
        idx -= 1;
    }
    let base = idx.clamp(0, 59) as u8 + 1;
    // Norway: zone 32 is widened westward to 3°E across band V (56°–64°N).
    if (56.0..64.0).contains(&lat) && (3.0..12.0).contains(&lon) {
        return 32;
    }
    // Svalbard: the odd zones 31/33/35/37 are widened (32/34/36 dropped) across
    // 72°–84°N, 0°–42°E.
    if (72.0..84.0).contains(&lat) && (0.0..42.0).contains(&lon) {
        return if lon < 9.0 {
            31
        } else if lon < 21.0 {
            33
        } else if lon < 33.0 {
            35
        } else {
            37
        };
    }
    base
}

/// The longitudes `[west, east)` that [`zone_in_band`] assigns to `zone` at a
/// UTM-band latitude, the Norway and Svalbard exceptions included; `None`
/// where the Svalbard exception drops the zone (32, 34 and 36 above 72°N).
/// Zone 60 also takes 180° itself.
pub(crate) fn zone_span(zone: u8, lat: f64) -> Option<(f64, f64)> {
    let west = f64::from(zone) * 6.0 - 186.0;
    if (56.0..64.0).contains(&lat) {
        match zone {
            31 => return Some((0.0, 3.0)),
            32 => return Some((3.0, 12.0)),
            _ => {}
        }
    }
    if (72.0..84.0).contains(&lat) {
        match zone {
            31 => return Some((0.0, 9.0)),
            32 | 34 | 36 => return None,
            33 => return Some((9.0, 21.0)),
            35 => return Some((21.0, 33.0)),
            37 => return Some((33.0, 42.0)),
            _ => {}
        }
    }
    Some((west, west + 6.0))
}

/// [`Utm::central_meridian_deg`] for a zone already known to be in `1..=60`.
pub(crate) fn central_meridian(zone: u8) -> f64 {
    f64::from(zone) * 6.0 - 183.0
}

impl Utm {
    /// The UTM longitude zone for a WGS-84 coordinate, applying the Norway and
    /// Svalbard exceptions.
    ///
    /// ```
    /// use geocoordinates::grids::Utm;
    /// use geocoordinates::{Coordinate, Error};
    ///
    /// assert_eq!(Utm::zone_for(Coordinate::wgs84(40.7128, -74.006)?)?, 18);
    /// assert_eq!(Utm::zone_for(Coordinate::wgs84(60.0, 5.0)?)?, 32); // Norway exception
    /// let pole = Coordinate::wgs84(85.0, 0.0)?;
    /// assert!(matches!(Utm::zone_for(pole), Err(Error::OutsideDomain { .. })));
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    ///
    /// # Errors
    /// [`Error::CrsMismatch`] for a non-WGS-84 coordinate;
    /// [`Error::OutsideDomain`] (operation `"UTM"`) for a latitude outside the
    /// UTM band `[-80, 84)` — 84°N itself is UPS territory.
    pub fn zone_for(coord: Coordinate) -> Result<u8> {
        require_wgs84(coord)?;
        check_band(coord)?;
        Ok(zone_in_band(coord.lat(), coord.lon()))
    }

    /// The central meridian (degrees) of a UTM zone.
    ///
    /// ```
    /// use geocoordinates::Error;
    /// use geocoordinates::grids::Utm;
    ///
    /// assert_eq!(Utm::central_meridian_deg(18)?, -75.0);
    /// assert!(matches!(Utm::central_meridian_deg(61), Err(Error::InvalidValue { .. })));
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    ///
    /// # Errors
    /// [`Error::InvalidValue`] (field `"zone"`) for a zone outside `1..=60`.
    pub fn central_meridian_deg(zone: u8) -> Result<f64> {
        check_zone(zone)?;
        Ok(central_meridian(zone))
    }

    /// Build a UTM coordinate from its parts, accepting only the forward
    /// image: a position [`Utm::try_from_coordinate`] can produce, so the
    /// value decodes to a point that projects back to it.
    ///
    /// ```
    /// use geocoordinates::Error;
    /// use geocoordinates::grids::{Utm, UtmHemisphere};
    ///
    /// let utm = Utm::new(18, UtmHemisphere::North, 583_959.37, 4_507_351.0)?;
    /// assert!((utm.to_coordinate().lat() - 40.7128).abs() < 1e-6);
    /// let err = Utm::new(18, UtmHemisphere::North, 950_000.0, 4_507_351.0);
    /// assert!(matches!(err, Err(Error::InvalidValue { field: "easting", .. })));
    /// // Inside the numeric ranges, but ≈ 89°N: north of the UTM band.
    /// let err = Utm::new(18, UtmHemisphere::North, 500_000.0, 9_900_000.0);
    /// assert!(matches!(err, Err(Error::InvalidValue { field: "northing", .. })));
    /// // At the equator 150 km easting is west of zone 1's 180° edge.
    /// let err = Utm::new(1, UtmHemisphere::North, 150_000.0, 0.0);
    /// assert!(matches!(err, Err(Error::InvalidValue { field: "easting", .. })));
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    ///
    /// # Errors
    /// [`Error::InvalidValue`] naming the offending field, checked in this
    /// order: `"zone"` outside `1..=60`; `"easting"` outside
    /// `100 000..=900 000` m; `"northing"` past the pole (above ≈ 9 997 965 m
    /// north, below ≈ 2 035 m south), or decoding to a latitude outside the
    /// hemisphere's part of the UTM band (`[0, 84)` north, `[-80, 0)` south);
    /// `"easting"` decoding to a longitude outside the zone at that latitude.
    /// A decoded point within about 0.1 mm of the image counts as inside it
    /// (so a southern 10 000 000 m, which is what a latitude a hair south of
    /// the equator projects to, is accepted), so every value the forward
    /// projection produces is accepted. NaN and the infinities are rejected.
    pub fn new(zone: u8, hemisphere: UtmHemisphere, easting: f64, northing: f64) -> Result<Utm> {
        let utm = Utm::from_grid(zone, hemisphere, easting, northing)?;
        let (lat, lon) = utm.inverse();
        match utm_image(zone, hemisphere, lat, lon) {
            Ok(_) => Ok(utm),
            Err(field) => Err(Error::InvalidValue {
                field,
                detail: format!(
                    "{easting} m E, {northing} m N decodes to {lat}°, {}° (wrapped), \
                     outside what zone {zone} {hemisphere:?} projects",
                    wrap_longitude(lon)
                ),
            }),
        }
    }

    /// A UTM position checked only against the projection's numeric domain
    /// (zone, easting range, northing short of the pole), not the forward
    /// image: MGRS decoding probes grid points across a whole square, some of
    /// them outside the zone. [`Utm::to_coordinate`] on such a value decodes
    /// without snapping and may name a point of another zone.
    pub(crate) fn from_grid(
        zone: u8,
        hemisphere: UtmHemisphere,
        easting: f64,
        northing: f64,
    ) -> Result<Utm> {
        check_zone(zone)?;
        check_range("easting", easting, MIN_EASTING, MAX_EASTING)?;
        check_northing(hemisphere, northing)?;
        Ok(Utm {
            zone,
            hemisphere,
            easting,
            northing,
        })
    }

    /// Longitude zone number, `1..=60`.
    ///
    /// ```
    /// use geocoordinates::grids::{Utm, UtmHemisphere};
    ///
    /// assert_eq!(Utm::new(33, UtmHemisphere::North, 500_000.0, 0.0)?.zone(), 33);
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    #[must_use]
    pub fn zone(self) -> u8 {
        self.zone
    }

    /// Hemisphere band.
    ///
    /// ```
    /// use geocoordinates::grids::{Utm, UtmHemisphere};
    ///
    /// let utm = Utm::new(56, UtmHemisphere::South, 334_000.0, 6_252_000.0)?;
    /// assert_eq!(utm.hemisphere(), UtmHemisphere::South);
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    #[must_use]
    pub fn hemisphere(self) -> UtmHemisphere {
        self.hemisphere
    }

    /// Easting in meters (500 000 m false easting applied).
    ///
    /// ```
    /// use geocoordinates::Coordinate;
    /// use geocoordinates::grids::Utm;
    ///
    /// // A point on zone 18's central meridian (75°W) sits at the false easting.
    /// let utm = Utm::try_from_coordinate(Coordinate::wgs84(40.0, -75.0)?)?;
    /// assert!((utm.easting_m() - 500_000.0).abs() < 1e-6);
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
    /// use geocoordinates::grids::Utm;
    ///
    /// // Just south of the equator, the false northing keeps it positive.
    /// let utm = Utm::try_from_coordinate(Coordinate::wgs84(-0.001, -75.0)?)?;
    /// assert!((9_999_800.0..10_000_000.0).contains(&utm.northing_m()));
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    #[must_use]
    pub fn northing_m(self) -> f64 {
        self.northing
    }

    /// Geodetic WGS-84 → UTM. Fails in the polar regions (use [`Ups`] there).
    ///
    /// The canonical inherent form behind [`TryFrom<Coordinate>`](Utm).
    ///
    /// ```
    /// use geocoordinates::grids::{Utm, UtmHemisphere};
    /// use geocoordinates::{Coordinate, Error};
    ///
    /// let utm = Utm::try_from_coordinate(Coordinate::wgs84(40.7128, -74.006)?)?;
    /// assert_eq!((utm.zone(), utm.hemisphere()), (18, UtmHemisphere::North));
    /// assert!((utm.easting_m() - 583_959.372).abs() < 1e-3);
    /// assert!((utm.northing_m() - 4_507_350.998).abs() < 1e-3);
    /// let pole = Utm::try_from_coordinate(Coordinate::wgs84(84.0, 0.0)?);
    /// assert!(matches!(pole, Err(Error::OutsideDomain { operation: "UTM", .. })));
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    ///
    /// # Errors
    /// [`Error::CrsMismatch`] for a non-WGS-84 coordinate;
    /// [`Error::OutsideDomain`] (operation `"UTM"`) for latitudes outside the
    /// UTM band (south of 80°S, or at or north of 84°N).
    pub fn try_from_coordinate(coord: Coordinate) -> Result<Utm> {
        let zone = Utm::zone_for(coord)?;
        let (lat, lon) = (coord.lat(), coord.lon());
        let (hemisphere, easting, northing) = project(lat, lon - central_meridian(zone));
        // The forward image is, by definition, what this produces; `Utm::new`
        // accepts it (its slack absorbs the inverse series' round-off).
        Ok(Utm {
            zone,
            hemisphere,
            easting,
            northing,
        })
    }

    /// UTM → geodetic WGS-84 coordinate, by the 6th-order Karney–Krüger
    /// inverse series (within about 10 nm, which is `f64` round-off).
    ///
    /// Infallible: the domain was validated at construction. The point is in
    /// the zone and hemisphere this value names, so
    /// [`Utm::try_from_coordinate`] on it gives them back: a decoded point a
    /// hair across an image edge (within about 0.1 mm) is moved onto it, and
    /// zone 60's 180° edge decodes just west of 180° rather than to −180°,
    /// which is zone 1.
    ///
    /// ```
    /// use geocoordinates::Coordinate;
    /// use geocoordinates::grids::Utm;
    ///
    /// let edge = Utm::try_from_coordinate(Coordinate::wgs84(0.0, 180.0)?)?;
    /// let back = edge.to_coordinate();
    /// assert!(back.lon() > 179.999_999 && back.lon() < 180.0);
    /// assert_eq!(Utm::try_from_coordinate(back)?.zone(), 60);
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    #[must_use]
    pub fn to_coordinate(self) -> Coordinate {
        let (lat, lon) = self.inverse();
        // An image point is already inside `[-180, 180)`, and is not wrapped:
        // `wrap_longitude` rounds, and could move a longitude an ulp west of
        // a zone meridian onto it. Only a value `Utm::from_grid` built
        // outside the image (an MGRS probe) needs wrapping.
        let (lat, lon) = utm_image(self.zone, self.hemisphere, lat, lon)
            .unwrap_or_else(|_| (lat, wrap_longitude(lon)));
        Coordinate::from_valid(lat, lon, None, Crs::Wgs84)
    }

    /// The inverse projection, unsnapped: the latitude clamped into
    /// `[-90, 90]`, the longitude unwrapped (the central meridian plus the
    /// series' offset, so a zone 1 point west of 180° comes out below −180).
    fn inverse(self) -> (f64, f64) {
        let (lat, d_lon) = unproject(self.hemisphere, self.easting, self.northing);
        (lat, central_meridian(self.zone) + d_lon)
    }
}

/// The transverse Mercator forward: the hemisphere, easting and northing
/// (false origin applied) of latitude `lat`, `d_lon` degrees east of the
/// central meridian.
fn project(lat: f64, d_lon: f64) -> (UtmHemisphere, f64, f64) {
    let d_lon = d_lon.to_radians();
    let t = SERIES.conformal_tan(lat.to_radians());
    let xi_p = libm::atan2(t, libm::cos(d_lon));
    let eta_p = libm::asinh(libm::sin(d_lon) / libm::hypot(t, libm::cos(d_lon)));
    let (xi, eta) = SERIES.tm_from_conformal(xi_p, eta_p);
    let easting = FALSE_EASTING + K0 * RECT_A * eta;
    let northing = K0 * RECT_A * xi;
    if lat < 0.0 {
        (
            UtmHemisphere::South,
            easting,
            northing + FALSE_NORTHING_SOUTH,
        )
    } else {
        (UtmHemisphere::North, easting, northing)
    }
}

/// The inverse of [`project`]: the latitude, clamped into `[-90, 90]`, and
/// the degrees east of the central meridian.
fn unproject(hemisphere: UtmHemisphere, easting: f64, northing: f64) -> (f64, f64) {
    let n0 = match hemisphere {
        UtmHemisphere::North => 0.0,
        UtmHemisphere::South => FALSE_NORTHING_SOUTH,
    };
    let xi = (northing - n0) / (K0 * RECT_A);
    let eta = (easting - FALSE_EASTING) / (K0 * RECT_A);
    let (xi_p, eta_p) = SERIES.conformal_from_tm(xi, eta);
    // atan2 keeps full precision near the poles, where asin(sin ξ' / cosh η')
    // loses digits.
    let (sinh_eta, cos_xi) = (libm::sinh(eta_p), libm::cos(xi_p));
    let chi = libm::atan2(libm::sin(xi_p), libm::hypot(sinh_eta, cos_xi));
    let lat = SERIES.geodetic_from_conformal(chi);
    let d_lon = libm::atan2(sinh_eta, cos_xi).to_degrees();
    (clamp_latitude(lat.to_degrees()), d_lon)
}

impl TryFrom<Coordinate> for Utm {
    type Error = crate::Error;

    /// Geodetic → UTM. Fails in the polar regions (use [`Ups`] there). Thin
    /// sugar over [`Utm::try_from_coordinate`].
    fn try_from(coord: Coordinate) -> Result<Self> {
        Utm::try_from_coordinate(coord)
    }
}

#[cfg(test)]
mod tests;
