//! Classic geodetic datum transforms via the 7-parameter Helmert
//! (Bursa-Wolf) model.
//!
//! Unlike the GCJ-02/BD-09 obfuscation transforms — whose inverses are
//! iterative and lossy — a Helmert transform is a closed-form rigid rotation,
//! translation, and scale of the geocentric (ECEF) frame, so these conversions
//! return bare types, not [`Approx`](crate::Approx). Two separate accuracies
//! apply:
//!
//! - **Computation.** Applying a transform is exact to floating-point
//!   round-off: geodetic → ECEF and ECEF → geodetic are both closed forms (see
//!   [`Ecef`]). Reversing one with [`Helmert::inverse_first_order`] /
//!   [`DatumTransform::inverse_first_order`] is exact for the translation-only
//!   catalog, but first-order — about a centimeter off — for a full
//!   seven-parameter set.
//! - **Parameters.** The built-in catalog ([`DatumTransform::catalog_to_wgs84`])
//!   uses regional *mean*, translation-only shifts from NIMA TR8350.2, which
//!   match a local realization of the datum only to meters or tens of meters.
//!   Each carries that published accuracy as
//!   [`DatumTransform::accuracy`], and
//!   [`Coordinate::try_to_crs`](crate::Coordinate::try_to_crs) reports it as the leg's
//!   [`max_error`](crate::Approx::max_error), plus, for an orthometric height
//!   (shifted as for ellipsoidal height 0), the measured horizontal effect of
//!   the omitted height.
//!
//! This module owns only the lightweight parametric path (a small catalog of
//! common datums: NAD27, Tokyo, Pulkovo-1942). Helmert (run through ECEF) is the
//! *only* parametric model offered: the abridged **Molodensky /
//! Molodensky-Badekas** transforms are deliberately omitted, as the ECEF Helmert
//! path is more general and at least as accurate. Higher-accuracy **grid-based**
//! transforms (NTv2, NADCON5), national grid projections, and the full EPSG
//! registry are out of scope here and are delegated to the deferred `proj`
//! feature (see
//! [STABILIZATION.md](https://github.com/justin13888/geocoordinates-rs/blob/master/STABILIZATION.md)).
//!
//! Transforms are **static**. Epoch / time-aware geodesy — plate-motion velocity
//! models, the 14-parameter (rate-of-change) transforms, and distinct ITRF
//! realizations — is out of scope for v1; sub-centimeter, time-varying work is
//! not a goal here.
//!
//! ```
//! use geocoordinates::{Coordinate, Crs, geodesy::DatumTransform};
//!
//! let tokyo_to_wgs84 = DatumTransform::catalog_to_wgs84(Crs::Tokyo).unwrap();
//! let tokyo = Coordinate::new(35.68, 139.77, Crs::Tokyo)?;
//! let wgs = tokyo_to_wgs84.apply(tokyo)?;
//! // The Tokyo datum sits several hundred meters off WGS 84.
//! assert!((wgs.lon() - tokyo.lon()).abs() > 0.002);
//! # Ok::<(), geocoordinates::Error>(())
//! ```

use core::f64::consts::PI;

use crate::coord::{Coordinate, Crs};
use crate::error::{Error, Result};
use crate::geodesy::ecef::Ecef;
use crate::geodesy::ellipsoid::ellipsoid_of_argument;
use crate::units::Length;

/// Arc-seconds → radians (the rotation parameters are published in arc-seconds).
const ARCSEC_TO_RAD: f64 = PI / (180.0 * 3600.0);

/// The seven Bursa-Wolf parameters of a Helmert datum transformation.
///
/// Translations are in meters, rotations in arc-seconds, and scale in
/// parts-per-million — the convention published by EPSG and national geodetic
/// agencies. Rotations use the **position-vector** (`PV`) sign convention.
///
/// ```
/// use geocoordinates::geodesy::{Ecef, Helmert};
///
/// // A 1 ppm scale change moves a point at one Earth radius by about 6.4 m.
/// let scale = Helmert { scale_ppm: 1.0, ..Helmert::IDENTITY };
/// let moved = scale.apply_ecef(Ecef::new(6_378_137.0, 0.0, 0.0)?)?;
/// assert!((moved.x_m() - 6_378_137.0 - 6.378_137).abs() < 1e-6);
/// # Ok::<(), geocoordinates::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Helmert {
    /// X-axis translation, meters.
    pub tx_m: f64,
    /// Y-axis translation, meters.
    pub ty_m: f64,
    /// Z-axis translation, meters.
    pub tz_m: f64,
    /// X-axis rotation, arc-seconds (position-vector convention).
    pub rx_arcsec: f64,
    /// Y-axis rotation, arc-seconds (position-vector convention).
    pub ry_arcsec: f64,
    /// Z-axis rotation, arc-seconds (position-vector convention).
    pub rz_arcsec: f64,
    /// Scale difference, parts-per-million.
    pub scale_ppm: f64,
}

impl Helmert {
    /// The identity transform (no translation, rotation, or scale).
    ///
    /// ```
    /// use geocoordinates::geodesy::{Ecef, Helmert};
    ///
    /// let p = Ecef::new(1.0, 2.0, 3.0)?;
    /// assert_eq!(Helmert::IDENTITY.apply_ecef(p)?, p);
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    pub const IDENTITY: Helmert = Helmert {
        tx_m: 0.0,
        ty_m: 0.0,
        tz_m: 0.0,
        rx_arcsec: 0.0,
        ry_arcsec: 0.0,
        rz_arcsec: 0.0,
        scale_ppm: 0.0,
    };

    /// Apply the transform to a geocentric (ECEF) position.
    ///
    /// Position-vector (`PV`) convention, linearized for the small rotation
    /// angles: `x' = T + (1 + s)·R·x`, where `R = I + Ω` and `Ω` is the
    /// skew-symmetric matrix of the rotation vector (so `R·x ≈ x + ω × x`).
    ///
    /// # Errors
    /// - [`Error::InvalidValue`] (field `"helmert"`) when a parameter is not
    ///   finite;
    /// - [`Error::InvalidValue`] (field `"ecef"`) when the transformed
    ///   position overflows `f64`, which takes a position near 1.8e308 m.
    ///
    /// ```
    /// use geocoordinates::{Error, geodesy::{Ecef, Helmert}};
    ///
    /// let shift = Helmert { tx_m: -8.0, ty_m: 160.0, tz_m: 176.0, ..Helmert::IDENTITY };
    /// assert_eq!(shift.apply_ecef(Ecef::new(0.0, 0.0, 0.0)?)?, Ecef::new(-8.0, 160.0, 176.0)?);
    /// let broken = Helmert { tx_m: f64::NAN, ..Helmert::IDENTITY };
    /// assert!(matches!(
    ///     broken.apply_ecef(Ecef::new(0.0, 0.0, 0.0)?),
    ///     Err(Error::InvalidValue { field: "helmert", .. })
    /// ));
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    pub fn apply_ecef(self, ecef: Ecef) -> Result<Ecef> {
        self.check_finite()?;
        let rx = self.rx_arcsec * ARCSEC_TO_RAD;
        let ry = self.ry_arcsec * ARCSEC_TO_RAD;
        let rz = self.rz_arcsec * ARCSEC_TO_RAD;
        let s = 1.0 + self.scale_ppm * 1e-6;
        let (x, y, z) = (ecef.x_m(), ecef.y_m(), ecef.z_m());
        Ecef::new(
            self.tx_m + s * (x - rz * y + ry * z),
            self.ty_m + s * (rz * x + y - rx * z),
            self.tz_m + s * (-ry * x + rx * y + z),
        )
        .map_err(|_| Error::InvalidValue {
            field: "ecef",
            detail: "the transformed position overflows f64".into(),
        })
    }

    /// The first-order inverse transform, by negating every parameter.
    ///
    /// **Approximate** unless the transform is translation-only (as every
    /// built-in catalog entry is), where negation is the exact inverse. With
    /// rotations or scale it is the standard first-order Bursa-Wolf inverse,
    /// and a there-and-back round trip leaves a residual of roughly
    /// `(θ + s)·|t| + (θ² + s²)·r`, where `θ` is the rotation in radians, `s`
    /// the scale difference, `|t|` the translation length, and `r` ≈ 6.4e6 m.
    /// For a full published set such as WGS-84 → OSGB36 (≈ 20 ppm, ≈ 720 m)
    /// that is about a centimeter.
    ///
    /// ```
    /// use geocoordinates::geodesy::{Ecef, Helmert};
    ///
    /// let shift = Helmert { tx_m: 10.0, ..Helmert::IDENTITY };
    /// let p = Ecef::new(1.0, 2.0, 3.0)?;
    /// assert_eq!(shift.inverse_first_order().apply_ecef(shift.apply_ecef(p)?)?, p);
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    #[must_use]
    pub fn inverse_first_order(self) -> Helmert {
        Helmert {
            tx_m: -self.tx_m,
            ty_m: -self.ty_m,
            tz_m: -self.tz_m,
            rx_arcsec: -self.rx_arcsec,
            ry_arcsec: -self.ry_arcsec,
            rz_arcsec: -self.rz_arcsec,
            scale_ppm: -self.scale_ppm,
        }
    }

    /// Rejects a transform with a non-finite parameter, as
    /// [`Error::InvalidValue`] naming `"helmert"`.
    fn check_finite(self) -> Result<()> {
        let finite = [
            self.tx_m,
            self.ty_m,
            self.tz_m,
            self.rx_arcsec,
            self.ry_arcsec,
            self.rz_arcsec,
            self.scale_ppm,
        ]
        .iter()
        .all(|v| v.is_finite());
        if finite {
            Ok(())
        } else {
            Err(Error::InvalidValue {
                field: "helmert",
                detail: "all seven parameters must be finite".into(),
            })
        }
    }
}

/// A complete datum transformation: a source and a target reference system,
/// the Helmert shift between their frames, and the shift's published accuracy.
///
/// Applying it runs geodetic → ECEF → [`Helmert`] → geodetic, on the
/// ellipsoid of each reference system ([`Ellipsoid::for_crs`]), so the
/// ellipsoids can never contradict the systems they belong to.
///
/// [`Ellipsoid::for_crs`]: crate::geodesy::Ellipsoid::for_crs
///
/// Valid by construction: build one with [`DatumTransform::new`] or take a
/// catalogued one from [`DatumTransform::catalog_to_wgs84`]. Both systems are
/// geodetic datums (not GCJ-02 or BD-09), the Helmert parameters are finite,
/// and the accuracy, when given, is finite and non-negative. Deserialization
/// goes through [`DatumTransform::new`].
///
/// ```
/// use geocoordinates::{Coordinate, Crs, Length, geodesy::DatumTransform};
///
/// let nad27_to_wgs84 = DatumTransform::catalog_to_wgs84(Crs::Nad27).unwrap();
/// let wgs = nad27_to_wgs84.apply(Coordinate::new(40.0, -100.0, Crs::Nad27)?)?;
/// assert_eq!(wgs.crs(), Crs::Wgs84);
/// // TR8350.2 publishes ±5 m, ±5 m, ±6 m for this mean shift.
/// assert_eq!(nad27_to_wgs84.accuracy(), Some(Length::from_meters(86f64.sqrt())));
/// # Ok::<(), geocoordinates::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "DatumTransformRecord"))]
pub struct DatumTransform {
    from_crs: Crs,
    to_crs: Crs,
    helmert: Helmert,
    #[cfg_attr(feature = "serde", serde(rename = "accuracy_m"))]
    accuracy: Option<Length>,
}

/// Unvalidated serde shape of [`DatumTransform`]; deserialization goes
/// through [`DatumTransform::new`].
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
struct DatumTransformRecord {
    from_crs: Crs,
    to_crs: Crs,
    helmert: Helmert,
    #[serde(rename = "accuracy_m")]
    accuracy: Option<Length>,
}

#[cfg(feature = "serde")]
impl TryFrom<DatumTransformRecord> for DatumTransform {
    type Error = Error;

    fn try_from(r: DatumTransformRecord) -> Result<Self> {
        DatumTransform::new(r.from_crs, r.to_crs, r.helmert, r.accuracy)
    }
}

impl DatumTransform {
    /// Build a transform carrying `from_crs` to `to_crs` by `helmert`, with
    /// `accuracy` the accuracy of the parameters themselves (`None` when no
    /// estimate is published).
    ///
    /// # Errors
    /// - [`Error::InvalidValue`] (field `"from_crs"` or `"to_crs"`) when that
    ///   system is GCJ-02 or BD-09, which are not geodetic datums and have no
    ///   ellipsoid;
    /// - [`Error::InvalidValue`] (field `"helmert"`) when a Helmert parameter
    ///   is not finite, and (field `"accuracy"`) when `accuracy` is negative
    ///   or not finite.
    ///
    /// ```
    /// use geocoordinates::{Crs, Error, Length, geodesy::{DatumTransform, Helmert}};
    ///
    /// let shift = Helmert { tx_m: -8.0, ty_m: 160.0, tz_m: 176.0, ..Helmert::IDENTITY };
    /// let t = DatumTransform::new(Crs::Nad27, Crs::Wgs84, shift, Some(Length::from_meters(10.0)))?;
    /// assert_eq!(t.to_crs(), Crs::Wgs84);
    /// assert!(matches!(
    ///     DatumTransform::new(Crs::Gcj02, Crs::Wgs84, shift, None),
    ///     Err(Error::InvalidValue { field: "from_crs", .. })
    /// ));
    /// assert!(matches!(
    ///     DatumTransform::new(Crs::Nad27, Crs::Wgs84, shift, Some(Length::from_meters(-1.0))),
    ///     Err(Error::InvalidValue { field: "accuracy", .. })
    /// ));
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    pub fn new(
        from_crs: Crs,
        to_crs: Crs,
        helmert: Helmert,
        accuracy: Option<Length>,
    ) -> Result<Self> {
        ellipsoid_of_argument(from_crs, "from_crs")?;
        ellipsoid_of_argument(to_crs, "to_crs")?;
        helmert.check_finite()?;
        if accuracy.is_some_and(|a| !a.meters().is_finite() || a.meters() < 0.0) {
            return Err(Error::InvalidValue {
                field: "accuracy",
                detail: "must be finite and non-negative".into(),
            });
        }
        Ok(DatumTransform {
            from_crs,
            to_crs,
            helmert,
            accuracy,
        })
    }

    /// The built-in transform carrying `datum` to WGS-84, if one is catalogued.
    ///
    /// Each is a regional mean, translation-only shift from NIMA TR8350.2
    /// (Third Edition, Amendment 1, 3 January 2000), with its published
    /// accuracy in [`accuracy`](Self::accuracy):
    ///
    /// | Datum | Entry | Shift (m) | Accuracy |
    /// |---|---|---|---|
    /// | NAD27 | App. B.6, NAS-C, mean solution (CONUS) | −8, 160, 176 | ±5, ±5, ±6 m → √86 ≈ 9.27 m |
    /// | Tokyo | App. B.3, TOY-M, mean solution (Japan, Okinawa, South Korea) | −148, 507, 685 | ±20, ±5, ±20 m → √825 ≈ 28.72 m |
    /// | Pulkovo-1942 | App. C.2, PUK, Russia | 28, −130, −95 | none published (`None`) |
    ///
    /// Returns `None` for exactly three values: [`Crs::Wgs84`] (no shift
    /// needed), and [`Crs::Gcj02`] and [`Crs::Bd09`], the China obfuscation
    /// systems, which are not Helmert-related to WGS-84 (use the
    /// [`china`](crate::china) typed conversions). Every other [`Crs`] has an
    /// entry in the table above.
    ///
    /// ```
    /// use geocoordinates::{Crs, geodesy::DatumTransform};
    ///
    /// let tokyo = DatumTransform::catalog_to_wgs84(Crs::Tokyo).unwrap();
    /// assert_eq!(tokyo.from_crs(), Crs::Tokyo);
    /// assert!(DatumTransform::catalog_to_wgs84(Crs::Wgs84).is_none());
    /// ```
    #[must_use]
    pub fn catalog_to_wgs84(datum: Crs) -> Option<DatumTransform> {
        match HubRoute::of(datum) {
            HubRoute::Helmert(transform) => Some(transform),
            HubRoute::Wgs84 | HubRoute::Gcj02 | HubRoute::Bd09 => None,
        }
    }

    /// The source reference system.
    ///
    /// ```
    /// use geocoordinates::{Crs, geodesy::DatumTransform};
    ///
    /// let t = DatumTransform::catalog_to_wgs84(Crs::Pulkovo42).unwrap();
    /// assert_eq!(t.from_crs(), Crs::Pulkovo42);
    /// ```
    #[must_use]
    // A getter for the source CRS, paired with `to_crs`, not a `from_*`
    // constructor; renaming it is outside the receiver sweep (G47).
    #[allow(clippy::wrong_self_convention)]
    pub fn from_crs(self) -> Crs {
        self.from_crs
    }

    /// The target reference system.
    ///
    /// ```
    /// use geocoordinates::{Crs, geodesy::DatumTransform};
    ///
    /// let t = DatumTransform::catalog_to_wgs84(Crs::Pulkovo42).unwrap();
    /// assert_eq!(t.to_crs(), Crs::Wgs84);
    /// ```
    #[must_use]
    pub fn to_crs(self) -> Crs {
        self.to_crs
    }

    /// The Helmert parameters carrying the source frame to the target frame.
    ///
    /// ```
    /// use geocoordinates::{Crs, geodesy::DatumTransform};
    ///
    /// // The catalog is translation-only.
    /// let h = DatumTransform::catalog_to_wgs84(Crs::Nad27).unwrap().helmert();
    /// assert_eq!((h.tx_m, h.ty_m, h.tz_m), (-8.0, 160.0, 176.0));
    /// assert_eq!((h.rx_arcsec, h.ry_arcsec, h.rz_arcsec, h.scale_ppm), (0.0, 0.0, 0.0, 0.0));
    /// ```
    #[must_use]
    pub fn helmert(self) -> Helmert {
        self.helmert
    }

    /// The accuracy of the parameters: how far the modeled shift may be from
    /// the local realization of the datum, or `None` when no estimate is
    /// published.
    ///
    /// For the catalog this is the root-sum-square of TR8350.2's per-axis
    /// `±` figures for ΔX, ΔY and ΔZ (see
    /// [`catalog_to_wgs84`](Self::catalog_to_wgs84)). Those are statistical
    /// estimates over the stations the mean was fitted to, not a hard maximum,
    /// and a point far from that region can be worse.
    ///
    /// ```
    /// use geocoordinates::{Crs, Length, geodesy::DatumTransform};
    ///
    /// let tokyo = DatumTransform::catalog_to_wgs84(Crs::Tokyo).unwrap();
    /// assert_eq!(tokyo.accuracy(), Some(Length::from_meters(825f64.sqrt())));
    /// // TR8350.2 publishes no error estimate for Pulkovo-1942.
    /// assert_eq!(DatumTransform::catalog_to_wgs84(Crs::Pulkovo42).unwrap().accuracy(), None);
    /// ```
    #[must_use]
    pub fn accuracy(self) -> Option<Length> {
        self.accuracy
    }

    /// Transform a geodetic coordinate from the source to the target datum,
    /// tagging the result with [`to_crs`](Self::to_crs).
    ///
    /// The computation is exact to round-off; the result is only as accurate
    /// as the Helmert parameters ([`accuracy`](Self::accuracy)). A 2-D
    /// input gives a 2-D output: the shifted ellipsoidal height is dropped.
    ///
    /// # Errors
    /// - [`Error::CrsMismatch`] when `coord` is not in
    ///   [`from_crs`](Self::from_crs);
    /// - [`Error::InvalidValue`] (field `"height"`) when `coord` carries an
    ///   orthometric height, which needs a geoid model to become ellipsoidal,
    ///   or a height so large that the shifted position overflows;
    /// - [`Error::InvalidValue`] (field `"helmert"`) when the parameters are
    ///   so large (finite, but near `f64::MAX`) that the shift overflows even
    ///   at zero height.
    ///
    /// ```
    /// use geocoordinates::{Coordinate, Crs, Error, geodesy::DatumTransform};
    ///
    /// let nad27_to_wgs84 = DatumTransform::catalog_to_wgs84(Crs::Nad27).unwrap();
    /// let wgs = nad27_to_wgs84.apply(Coordinate::new(40.0, -100.0, Crs::Nad27)?)?;
    /// assert_eq!(wgs.crs(), Crs::Wgs84);
    /// assert!(wgs.height().is_none()); // 2-D in, 2-D out
    /// // A coordinate already in WGS-84 is not this transform's input.
    /// assert!(matches!(
    ///     nad27_to_wgs84.apply(Coordinate::wgs84(40.0, -100.0)?),
    ///     Err(Error::CrsMismatch { expected: Crs::Nad27, found: Crs::Wgs84 })
    /// ));
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    pub fn apply(self, coord: Coordinate) -> Result<Coordinate> {
        if coord.crs() != self.from_crs {
            return Err(Error::CrsMismatch {
                expected: self.from_crs,
                found: coord.crs(),
            });
        }
        let had_height = coord.height().is_some();
        // The parameters are finite by construction, so the only failure is an
        // overflowing shift. Finite parameters can still be huge (`new` checks
        // only finiteness), so blame the height only when the same shift of
        // the point at zero height does not overflow.
        let shifted = self
            .helmert
            .apply_ecef(Ecef::try_from_coordinate(coord)?)
            .map_err(|_| {
                let ground = Coordinate::from_valid(coord.lat(), coord.lon(), None, coord.crs());
                let params_overflow = Ecef::try_from_coordinate(ground)
                    .and_then(|e| self.helmert.apply_ecef(e))
                    .is_err();
                if params_overflow {
                    Error::InvalidValue {
                        field: "helmert",
                        detail:
                            "the parameters are so large that the shifted position overflows f64"
                                .into(),
                    }
                } else {
                    Error::InvalidValue {
                        field: "height",
                        detail: "the shifted position overflows f64".into(),
                    }
                }
            })?;
        let result = shifted.try_to_coordinate(self.to_crs)?;
        if had_height {
            Ok(result)
        } else {
            Ok(Coordinate::from_valid(
                result.lat(),
                result.lon(),
                None,
                result.crs(),
            ))
        }
    }

    /// The reverse transform: swaps the reference systems and takes
    /// [`Helmert::inverse_first_order`] of the shift, keeping the accuracy.
    ///
    /// Exact for translation-only shifts (the whole built-in catalog);
    /// otherwise it inherits the first-order error of
    /// [`Helmert::inverse_first_order`], about a centimeter for a full
    /// seven-parameter set.
    ///
    /// ```
    /// use geocoordinates::{Crs, geodesy::DatumTransform};
    ///
    /// let back = DatumTransform::catalog_to_wgs84(Crs::Nad27).unwrap().inverse_first_order();
    /// assert_eq!((back.from_crs(), back.to_crs()), (Crs::Wgs84, Crs::Nad27));
    /// ```
    #[must_use]
    pub fn inverse_first_order(self) -> DatumTransform {
        DatumTransform {
            from_crs: self.to_crs,
            to_crs: self.from_crs,
            helmert: self.helmert.inverse_first_order(),
            accuracy: self.accuracy,
        }
    }
}

/// How a reference system reaches the WGS-84 hub of
/// [`Coordinate::try_to_crs`](crate::Coordinate::try_to_crs): one variant per route, so the match
/// over [`Crs`] in [`HubRoute::of`] is the single, exhaustive catalog lookup.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum HubRoute {
    /// Already WGS-84; no shift.
    Wgs84,
    /// GCJ-02, reached by the [`china`](crate::china) typed offset.
    Gcj02,
    /// BD-09, reached by the [`china`](crate::china) typed offset.
    Bd09,
    /// A classic datum, reached by its catalogued Helmert transform.
    Helmert(DatumTransform),
}

/// Root-sum-square of a translation's published per-axis `±` figures.
fn rss_m(x: f64, y: f64, z: f64) -> f64 {
    (x * x + y * y + z * z).sqrt()
}

impl HubRoute {
    /// The route `datum` takes to WGS-84. Exhaustive: adding a [`Crs`]
    /// variant must force a decision here, never a silent WGS-84
    /// fallthrough.
    pub(crate) fn of(datum: Crs) -> HubRoute {
        // NIMA TR8350.2 (3rd ed., Amendment 1) mean translation-only shifts;
        // see `DatumTransform::catalog_to_wgs84` for the table entries.
        let helmert = |tx_m, ty_m, tz_m, accuracy: Option<f64>| {
            HubRoute::Helmert(DatumTransform {
                from_crs: datum,
                to_crs: Crs::Wgs84,
                helmert: Helmert {
                    tx_m,
                    ty_m,
                    tz_m,
                    ..Helmert::IDENTITY
                },
                accuracy: accuracy.map(Length::from_meters),
            })
        };
        match datum {
            Crs::Wgs84 => HubRoute::Wgs84,
            Crs::Gcj02 => HubRoute::Gcj02,
            Crs::Bd09 => HubRoute::Bd09,
            Crs::Nad27 => helmert(-8.0, 160.0, 176.0, Some(rss_m(5.0, 5.0, 6.0))),
            Crs::Tokyo => helmert(-148.0, 507.0, 685.0, Some(rss_m(20.0, 5.0, 20.0))),
            // Appendix C.2: "error estimates are not available".
            Crs::Pulkovo42 => helmert(28.0, -130.0, -95.0, None),
        }
    }
}

#[cfg(test)]
mod tests;
