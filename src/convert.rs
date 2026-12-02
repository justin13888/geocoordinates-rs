//! Central runtime conversion dispatch over [`Crs`]:
//! [`Coordinate::try_to_crs`].
//!
//! This is the *runtime* path: it dispatches on a [`Crs`] tag and returns an
//! [`Approx`] because some target systems (GCJ-02/BD-09 inverses) are only
//! reachable approximately. When the source and target are known at compile
//! time, prefer the typed newtype conversions (e.g. [`Wgs84::to_gcj02`](crate::china::Wgs84::to_gcj02)),
//! which return bare types where no inversion is involved.
//!
//! Every modeled [`Crs`] pair has a route, so there is no reachability query:
//! the only failures are the domain edges [`Coordinate::try_to_crs`] documents.
//!
//! Conversions are per-coordinate; batch / vectorized conversion is left to the
//! caller (iterate, or parallelize with e.g. `rayon`) rather than offered as a
//! dedicated API.

use crate::approx::Approx;
use crate::china::{Bd09, Gcj02, Wgs84};
use crate::coord::{Coordinate, Crs, Height, LatLon};
use crate::error::Result;
use crate::geodesy::{DatumTransform, HubRoute, geodesic_distance};

impl Coordinate {
    /// Convert this coordinate from its own [`Crs`] to `to`.
    ///
    /// Routes through WGS-84 as the hub: China systems use the typed
    /// [`china`](crate::china) conversions; classic datums (NAD27, Tokyo,
    /// Pulkovo-1942) use the 7-parameter Helmert transforms from
    /// [`geodesy::DatumTransform`](crate::geodesy::DatumTransform). The full EPSG/national-grid long
    /// tail is delegated to the deferred `proj` feature (see
    /// [STABILIZATION.md](https://github.com/justin13888/geocoordinates-rs/blob/master/STABILIZATION.md)).
    /// GCJ-02 ↔ BD-09 skips the hub: GCJ-02 → BD-09 is the exact forward nudge,
    /// and BD-09 → GCJ-02 the refined inverse
    /// [`Bd09::try_to_gcj02_refined`](crate::china::Bd09::try_to_gcj02_refined)
    /// alone, so neither carries a GCJ-02 inverse's error.
    ///
    /// The result is wrapped in [`Approx`] because several legs are approximate.
    /// [`Approx::max_error`] is the sum of the legs' error estimates:
    ///
    /// - the iterative GCJ-02 / BD-09 inverses report their own bound;
    /// - the forward China offsets are exact and report `0.0`;
    /// - each Helmert datum shift (NAD27, Tokyo, Pulkovo-1942, in either
    ///   direction) reports its parameters' published accuracy,
    ///   [`DatumTransform::accuracy`](crate::geodesy::DatumTransform::accuracy):
    ///   about 9.27 m for NAD27 and 28.72 m for Tokyo (the root-sum-square of
    ///   NIMA TR8350.2's per-axis figures, a statistical estimate rather than a
    ///   hard maximum), and `f64::INFINITY` for Pulkovo-1942, for which no
    ///   estimate is published (serialized as `null` under the `serde` feature;
    ///   see [`Approx`]). The computation itself is exact to round-off, and
    ///   the catalog is translation-only, so reversing a shift adds nothing.
    ///   For an orthometric height the leg's figure also adds the measured
    ///   horizontal effect of the omitted height (see **Heights** below).
    ///
    /// **Heights.** The China legs are 2-D: any height passes through
    /// unchanged. A Helmert leg shifts an ellipsoidal height in 3-D, and a 2-D
    /// coordinate stays 2-D. An **orthometric** height `H` refers to the
    /// geoid, which no leg models, so its vertical datum is not converted: the
    /// horizontal position is shifted as for ellipsoidal height 0 and
    /// [`Height::Orthometric`](crate::Height::Orthometric) is carried through
    /// unchanged. The point's true ellipsoidal height is not 0, so that leg's
    /// bound also counts the horizontal effect of the omitted height, measured
    /// for every ellipsoidal height the point could have: within
    /// `|H| + 110 m + |d|` of 0, where 110 m bounds the geoid undulation
    /// against WGS-84 and `d` is how far a classic source datum's ellipsoid
    /// sits from WGS-84's at the point (0 from WGS-84). For a translation `t`
    /// it is at most about `|t| · (|H| + 110 m + |d|) / R`: for Tokyo's 862 m
    /// shift in Japan, under 3 cm at sea level and under 1.4 m at 10 km.
    ///
    /// The GCJ-02 legs never fail. A refined inverse that cannot converge (an
    /// input in the gap the GCJ-02 box edge leaves) reports its residual in the
    /// bound rather than failing.
    ///
    /// # Errors
    /// Every modeled [`Crs`] pair has a route and `self` is valid by construction,
    /// so this fails only where a leg's domain ends:
    ///
    /// - [`Error::OutsideDomain`](crate::Error::OutsideDomain) (operation
    ///   `"BD-09"` or `"BD-09 inverse"`) when a BD-09 leg would carry a latitude
    ///   past a pole, within about 0.006° of one;
    /// - [`Error::InvalidValue`](crate::Error::InvalidValue) (field `height`) when
    ///   a leg is a Helmert datum shift and `self`'s height is so large that the
    ///   shifted position overflows, as
    ///   [`DatumTransform::apply`](crate::geodesy::DatumTransform::apply)
    ///   documents.
    ///
    /// ```
    /// use geocoordinates::{Coordinate, Crs, Height};
    ///
    /// let gcj = Coordinate::gcj02(39.916_404, 116.410_244)?;
    /// let wgs = gcj.try_to_crs(Crs::Wgs84)?;
    /// assert_eq!(wgs.value().crs(), Crs::Wgs84);
    /// assert_eq!(wgs.max_error().meters(), 0.5); // the refined GCJ-02 inverse
    ///
    /// // An orthometric height crosses a Helmert shift unchanged; the bound
    /// // grows past Tokyo's 28.72 m by the omitted height's few centimeters.
    /// let tokyo = Coordinate::new(35.65, 139.73, Crs::Tokyo)?
    ///     .with_height(Height::Orthometric(40.0))?;
    /// let wgs = tokyo.try_to_crs(Crs::Wgs84)?;
    /// assert_eq!(wgs.value().height(), Some(Height::Orthometric(40.0)));
    /// assert!(wgs.max_error().meters() > 28.72 && wgs.max_error().meters() < 28.8);
    ///
    /// // The BD-09 nudge would carry a point at the North Pole past it.
    /// let pole = Coordinate::gcj02(90.0, 0.0)?;
    /// assert!(matches!(
    ///     pole.try_to_crs(Crs::Bd09),
    ///     Err(geocoordinates::Error::OutsideDomain { .. })
    /// ));
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    pub fn try_to_crs(self, to: Crs) -> Result<Approx<Coordinate>> {
        if self.crs() == to {
            return Ok(Approx::from_valid(self, 0.0));
        }
        // GCJ-02 → BD-09 is an exact direct transform. Routing it through the WGS-84
        // hub would taint the result with the GCJ-02 inverse error, so take the
        // direct path and keep it exact.
        if self.crs() == Crs::Gcj02 && to == Crs::Bd09 {
            let b = Gcj02::from_valid(self.lat(), self.lon()).try_to_bd09()?;
            return Ok(Approx::from_valid(carry(self, b), 0.0));
        }
        // BD-09 → GCJ-02 likewise has a direct refined inverse. The hub would chain
        // two refined inverses and an exact forward offset, doubling the bound, and
        // near the GCJ-02 box edge would carry the GCJ-02 inverse's residual in.
        if self.crs() == Crs::Bd09 && to == Crs::Gcj02 {
            let g = Bd09::from_valid(self.lat(), self.lon()).try_to_gcj02_refined()?;
            return Ok(Approx::from_valid(
                carry(self, *g.value()),
                g.max_error().meters(),
            ));
        }
        // Everything else routes through WGS-84, accumulating the per-leg bounds.
        let hub = to_wgs84(self)?;
        let hub_error = hub.max_error().meters();
        let target = from_wgs84(hub.into_inner(), to)?;
        Ok(Approx::from_valid(
            target.into_inner(),
            hub_error + target.max_error().meters(),
        ))
    }
}

/// Convert `coord` to a WGS-84 [`Coordinate`], carrying the per-leg error bound.
fn to_wgs84(coord: Coordinate) -> Result<Approx<Coordinate>> {
    Ok(match HubRoute::of(coord.crs()) {
        HubRoute::Wgs84 => Approx::from_valid(coord, 0.0),
        HubRoute::Gcj02 => {
            let w = Gcj02::from_valid(coord.lat(), coord.lon()).to_wgs84_refined();
            Approx::from_valid(carry(coord, *w.value()), w.max_error().meters())
        }
        HubRoute::Bd09 => {
            let w = Bd09::from_valid(coord.lat(), coord.lon()).try_to_wgs84_refined()?;
            Approx::from_valid(carry(coord, *w.value()), w.max_error().meters())
        }
        HubRoute::Helmert(dt) => helmert_leg(dt, coord)?,
    })
}

/// Convert a WGS-84 [`Coordinate`] to `to`, carrying the per-leg error bound.
fn from_wgs84(wgs: Coordinate, to: Crs) -> Result<Approx<Coordinate>> {
    let w = Wgs84::from_valid(wgs.lat(), wgs.lon());
    Ok(match HubRoute::of(to) {
        HubRoute::Wgs84 => Approx::from_valid(wgs, 0.0),
        HubRoute::Gcj02 => Approx::from_valid(carry(wgs, w.to_gcj02()), 0.0),
        HubRoute::Bd09 => Approx::from_valid(carry(wgs, w.try_to_bd09()?), 0.0),
        HubRoute::Helmert(dt) => helmert_leg(dt.inverse_first_order(), wgs)?,
    })
}

/// A bound on the geoid undulation `N` against the WGS-84 ellipsoid (the
/// geoid's height above it), in meters: EGM2008 spans about −106 m to +86 m.
const GEOID_UNDULATION_BOUND_M: f64 = 110.0;

/// Shift `coord` across the Helmert leg `dt`, carrying the leg's error bound.
///
/// An ellipsoidal height (or none) takes the full transform. An orthometric
/// height `H` refers to the geoid, not to the source ellipsoid, and no geoid
/// model is available to make it ellipsoidal, so the horizontal position is
/// shifted as for ellipsoidal height 0 and `H` is carried through unchanged.
///
/// The point's true ellipsoidal height is `H + N` on WGS-84. A classic source
/// datum's ellipsoid sits `d` meters above or below WGS-84's at the point
/// (`d` is the WGS-84 height of the source ellipsoid's surface, which the
/// height-0 shift reports), so there it is within `|H| + 110 m + |d|` of 0.
/// The bound grows by the horizontal distance the shift puts between height
/// 0 and either end of that span ([`omitted_height_effect_m`]).
fn helmert_leg(dt: DatumTransform, coord: Coordinate) -> Result<Approx<Coordinate>> {
    let accuracy_m = dt.accuracy().map_or(f64::INFINITY, |a| a.meters());
    let Some(Height::Orthometric(h)) = coord.height() else {
        return Ok(Approx::from_valid(dt.apply(coord)?, accuracy_m));
    };
    let at = |h| Coordinate::from_valid(coord.lat(), coord.lon(), h, coord.crs());
    let ground = at(None);
    let shifted = dt.apply(at(Some(Height::Ellipsoidal(0.0))))?;
    let separation_m = match shifted.height() {
        Some(Height::Ellipsoidal(d)) if dt.from_crs() != Crs::Wgs84 => d.abs(),
        _ => 0.0,
    };
    let span_m = h.abs() + GEOID_UNDULATION_BOUND_M + separation_m;
    let widening_m = omitted_height_effect_m(dt, ground, shifted, span_m)?;
    Ok(Approx::from_valid(
        Coordinate::from_valid(
            shifted.lat(),
            shifted.lon(),
            Some(Height::Orthometric(h)),
            shifted.crs(),
        ),
        accuracy_m + widening_m,
    ))
}

/// The horizontal effect of shifting `ground` (2-D, in `dt`'s source datum)
/// as if at height 0 when its ellipsoidal height is anywhere in
/// `[-span_m, span_m]`: the larger geodesic distance, on the target datum's
/// ellipsoid, from `shifted` (the height-0 result) to the shift of `ground`
/// at `+span_m` and at `-span_m`. For a span well below the Earth's radius
/// the effect is linear in the height, so the ends of the span bound every
/// height inside it; for an absurd span it saturates near the antipodal
/// distance, an honest "anywhere". For the translation-only catalog it is at
/// most about `|t|·span / R` (Tokyo's 862 m translation at a 150 m span:
/// about 2 cm); a rotation `θ` adds at most about `θ·span`.
///
/// # Errors
/// As for [`DatumTransform::apply`]: a span so large that the shifted
/// position overflows is [`Error::InvalidValue`](crate::Error::InvalidValue)
/// (field `height`).
fn omitted_height_effect_m(
    dt: DatumTransform,
    ground: Coordinate,
    shifted: Coordinate,
    span_m: f64,
) -> Result<f64> {
    let mut widening_m: f64 = 0.0;
    for h in [span_m, -span_m] {
        let at_h = Coordinate::from_valid(
            ground.lat(),
            ground.lon(),
            Some(Height::Ellipsoidal(h)),
            ground.crs(),
        );
        let probe = dt.apply(at_h)?;
        widening_m = widening_m.max(geodesic_distance(shifted, probe)?.meters());
    }
    Ok(widening_m)
}

/// Rebuild `orig` at the datum position `p`, tagged with `p`'s CRS and
/// carrying `orig`'s height (the China lat/lon transforms are 2-D; height
/// passes through unchanged). Both are valid by construction.
fn carry(orig: Coordinate, p: impl LatLon) -> Coordinate {
    Coordinate::from_valid(p.lat(), p.lon(), orig.height(), p.crs())
}

#[cfg(test)]
mod height_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;
    use crate::china::REFINED_BOUND_M;
    use crate::coord::Height;
    use crate::geodesy::haversine_distance;
    use crate::test_support::{REFERENCE_DEG, assert_close};

    // Reference triple from `test_support` (a single WGS-84 point and its exact
    // GCJ-02 / BD-09 images): (lat, lon).
    const WGS: (f64, f64) = (39.915, 116.404);
    const GCJ: (f64, f64) = (39.916_404_281_501_64, 116.410_244_499_169_38);
    const BD: (f64, f64) = (39.922_699_552_216_216, 116.416_627_243_787_33);

    #[test]
    fn same_crs_is_exact_identity() {
        let c = Coordinate::wgs84(WGS.0, WGS.1).unwrap();
        let r = c.try_to_crs(Crs::Wgs84).unwrap();
        assert_eq!(r.max_error().meters(), 0.0);
        assert_eq!(r.value().crs(), Crs::Wgs84);
        assert_close(r.value().lat(), WGS.0, 1e-12);
        assert_close(r.value().lon(), WGS.1, 1e-12);
    }

    #[test]
    fn wgs84_to_gcj02_is_exact() {
        let r = Coordinate::wgs84(WGS.0, WGS.1)
            .unwrap()
            .try_to_crs(Crs::Gcj02)
            .unwrap();
        assert_eq!(r.max_error().meters(), 0.0);
        assert_eq!(r.value().crs(), Crs::Gcj02);
        // Exactly the typed forward conversion.
        let g = Wgs84::new(WGS.0, WGS.1).unwrap().to_gcj02();
        assert_close(r.value().lat(), g.lat(), 1e-12);
        assert_close(r.value().lon(), g.lon(), 1e-12);
        assert_close(r.value().lat(), GCJ.0, REFERENCE_DEG);
        assert_close(r.value().lon(), GCJ.1, REFERENCE_DEG);
    }

    #[test]
    fn gcj02_to_wgs84_is_approximate() {
        let r = Coordinate::gcj02(GCJ.0, GCJ.1)
            .unwrap()
            .try_to_crs(Crs::Wgs84)
            .unwrap();
        // Bound is exactly the delegated refined-inverse bound (not re-derived).
        let direct = Gcj02::new(GCJ.0, GCJ.1).unwrap().to_wgs84_refined();
        assert!(r.max_error().meters() > 0.0);
        assert_close(r.max_error().meters(), direct.max_error().meters(), 1e-12);
        assert_close(r.value().lat(), direct.value().lat(), 1e-12);
        // Recovers the original WGS-84 within the stated bound.
        let bound = r.max_error().meters();
        crate::test_support::assert_within_meters(
            r.into_inner(),
            Coordinate::wgs84(WGS.0, WGS.1).unwrap(),
            bound,
        );
    }

    #[test]
    fn gcj02_to_bd09_stays_exact_via_direct_path() {
        let r = Coordinate::gcj02(GCJ.0, GCJ.1)
            .unwrap()
            .try_to_crs(Crs::Bd09)
            .unwrap();
        // The direct GCJ→BD path keeps it exact — no WGS-84 inverse error leaks in.
        assert_eq!(r.max_error().meters(), 0.0);
        assert_eq!(r.value().crs(), Crs::Bd09);
        let b = Gcj02::new(GCJ.0, GCJ.1).unwrap().try_to_bd09().unwrap();
        assert_close(r.value().lat(), b.lat(), 1e-12);
        assert_close(r.value().lon(), b.lon(), 1e-12);
        assert_close(r.value().lat(), BD.0, REFERENCE_DEG);
        assert_close(r.value().lon(), BD.1, REFERENCE_DEG);
    }

    /// #172: BD-09 → GCJ-02 takes the direct refined inverse, so its bound is
    /// that inverse's 0.5 m rather than the hub's 1.0 m, and a point near the
    /// GCJ-02 box edge comes back where it started instead of hundreds of
    /// meters away.
    #[test]
    fn bd09_to_gcj02_takes_the_direct_refined_inverse() {
        for (lat, lon) in [GCJ, (40.0, 72.006)] {
            let g = Gcj02::new(lat, lon).unwrap();
            let b = g.try_to_bd09().unwrap();
            let from = Coordinate::bd09(b.lat(), b.lon()).unwrap();
            let r = from.try_to_crs(Crs::Gcj02).unwrap();
            let direct = b.try_to_gcj02_refined().unwrap();
            assert_eq!(r.value().crs(), Crs::Gcj02);
            assert_eq!(r.max_error().meters(), REFINED_BOUND_M);
            assert_eq!(
                (r.value().lat(), r.value().lon()),
                (direct.value().lat(), direct.value().lon())
            );
            let back = Gcj02::new(r.value().lat(), r.value().lon()).unwrap();
            crate::test_support::assert_within_meters(back, g, REFINED_BOUND_M);
        }
    }

    #[test]
    fn bd09_to_wgs84_is_approximate() {
        let r = Coordinate::bd09(BD.0, BD.1)
            .unwrap()
            .try_to_crs(Crs::Wgs84)
            .unwrap();
        assert!(r.max_error().meters() > 0.0);
        let bound = r.max_error().meters();
        crate::test_support::assert_within_meters(
            r.into_inner(),
            Coordinate::wgs84(WGS.0, WGS.1).unwrap(),
            bound,
        );
    }

    /// NAD27 test point at 40°N 100°W with a zero ellipsoidal height.
    fn nad27_point() -> Coordinate {
        Coordinate::new(40.0, -100.0, Crs::Nad27)
            .unwrap()
            .with_height(Height::Ellipsoidal(0.0))
            .unwrap()
    }

    /// √(5² + 5² + 6²): TR8350.2's NAD27 CONUS mean-shift accuracy.
    const NAD27_ACCURACY_M: f64 = 9.273_618_495_495_704;
    /// √(20² + 5² + 20²): TR8350.2's Tokyo mean-shift accuracy.
    const TOKYO_ACCURACY_M: f64 = 28.722_813_232_690_143;

    #[test]
    fn nad27_to_wgs84_reports_the_published_accuracy() {
        // Same independent reference as the datum milestone. The bound is the
        // parameters' published accuracy, not zero.
        let nad27 = nad27_point();
        let r = nad27.try_to_crs(Crs::Wgs84).unwrap();
        assert_eq!(r.max_error().meters(), NAD27_ACCURACY_M);
        assert_eq!(r.value().crs(), Crs::Wgs84);
        assert_close(r.value().lat(), 40.000_009_482_759, 1e-8);
        assert_close(r.value().lon(), -100.000_417_622_218_8, 1e-8);
    }

    #[test]
    fn classic_datum_round_trips() {
        // The NAD27 catalog shift is translation-only, so the reverse leg's
        // negated parameters undo the forward leg and a round trip recovers the
        // input to round-off. Each leg still reports the parameters' accuracy.
        let nad27 = nad27_point();
        let w = nad27.try_to_crs(Crs::Wgs84).unwrap().into_inner();
        let back = w.try_to_crs(Crs::Nad27).unwrap();
        assert_eq!(back.max_error().meters(), NAD27_ACCURACY_M);
        assert_eq!(back.value().crs(), Crs::Nad27);
        assert_close(back.value().lat(), 40.0, 1e-12);
        assert_close(back.value().lon(), -100.0, 1e-12);
    }

    #[test]
    fn datum_to_datum_sums_both_helmert_legs() {
        let r = nad27_point().try_to_crs(Crs::Tokyo).unwrap();
        assert_eq!(r.value().crs(), Crs::Tokyo);
        assert_eq!(r.max_error().meters(), NAD27_ACCURACY_M + TOKYO_ACCURACY_M);
    }

    /// TR8350.2 publishes no error estimate for the Pulkovo-1942 (Russia)
    /// shift, so any route through it has no finite bound.
    #[test]
    fn pulkovo_legs_have_no_finite_bound() {
        let pulkovo = Coordinate::new(55.75, 37.62, Crs::Pulkovo42).unwrap();
        assert_eq!(
            pulkovo.try_to_crs(Crs::Wgs84).unwrap().max_error().meters(),
            f64::INFINITY
        );
        let wgs = Coordinate::wgs84(55.75, 37.62).unwrap();
        assert_eq!(
            wgs.try_to_crs(Crs::Pulkovo42).unwrap().max_error().meters(),
            f64::INFINITY
        );
    }

    /// An unbounded Pulkovo-1942 result survives a JSON round trip: JSON has
    /// no infinity, so the bound travels as `null` and reads back as infinity.
    #[cfg(feature = "serde")]
    #[test]
    fn pulkovo_result_round_trips_through_json() {
        let wgs = Coordinate::wgs84(55.75, 37.62).unwrap();
        let r = wgs.try_to_crs(Crs::Pulkovo42).unwrap();
        let json = serde_json::to_string(&r).unwrap();
        let back: Approx<Coordinate> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, r);
        assert_eq!(back.max_error().meters(), f64::INFINITY);
    }

    #[test]
    fn cross_datum_to_china_carries_the_helmert_accuracy() {
        // NAD27 → WGS-84 (Helmert) → GCJ-02 (typed forward, exact): the
        // composed bound is the Helmert leg's published accuracy alone.
        let nad27 = Coordinate::new(40.0, -100.0, Crs::Nad27).unwrap();
        let r = nad27.try_to_crs(Crs::Gcj02).unwrap();
        assert_eq!(r.max_error().meters(), NAD27_ACCURACY_M);
        assert_eq!(r.value().crs(), Crs::Gcj02);
        // Equals the explicit two-step route.
        let dt = DatumTransform::catalog_to_wgs84(Crs::Nad27).unwrap();
        let w = dt.apply(nad27).unwrap();
        let g = Wgs84::new(w.lat(), w.lon()).unwrap().to_gcj02();
        assert_close(r.value().lat(), g.lat(), 1e-12);
        assert_close(r.value().lon(), g.lon(), 1e-12);
    }

    #[test]
    fn cross_china_to_datum_accumulates_the_bound() {
        // BD-09 → WGS-84 (approx) → Tokyo (Helmert): the composed bound is the
        // BD-09 inverse bound plus the Tokyo shift's published accuracy.
        let r = Coordinate::bd09(BD.0, BD.1)
            .unwrap()
            .try_to_crs(Crs::Tokyo)
            .unwrap();
        let w = Bd09::new(BD.0, BD.1)
            .unwrap()
            .try_to_wgs84_refined()
            .unwrap();
        let dt = DatumTransform::catalog_to_wgs84(Crs::Tokyo).unwrap();
        let tokyo = dt
            .inverse_first_order()
            .apply(w.value().to_coordinate())
            .unwrap();
        assert_eq!(r.value().crs(), Crs::Tokyo);
        assert_close(
            r.max_error().meters(),
            w.max_error().meters() + TOKYO_ACCURACY_M,
            1e-12,
        );
        assert_close(r.value().lat(), tokyo.lat(), 1e-9);
        assert_close(r.value().lon(), tokyo.lon(), 1e-9);
    }

    #[test]
    fn china_conversion_carries_height() {
        // China transforms are 2-D — an attached height passes through unchanged.
        let g = Coordinate::gcj02(GCJ.0, GCJ.1)
            .unwrap()
            .with_height(Height::Orthometric(123.0))
            .unwrap();
        for to in [Crs::Bd09, Crs::Wgs84] {
            let r = g.try_to_crs(to).unwrap();
            assert_eq!(r.value().height(), Some(Height::Orthometric(123.0)));
        }
        let b = Coordinate::bd09(BD.0, BD.1)
            .unwrap()
            .with_height(Height::Orthometric(7.0))
            .unwrap();
        let r = b.try_to_crs(Crs::Gcj02).unwrap();
        assert_eq!(r.value().height(), Some(Height::Orthometric(7.0)));
    }

    const ALL: [Crs; 6] = [
        Crs::Wgs84,
        Crs::Gcj02,
        Crs::Bd09,
        Crs::Nad27,
        Crs::Tokyo,
        Crs::Pulkovo42,
    ];

    /// Every modeled pair has a route: a mid-latitude point converts between
    /// all of them.
    #[test]
    fn every_pair_converts() {
        for from in ALL {
            let c = Coordinate::new(WGS.0, WGS.1, from).unwrap();
            for to in ALL {
                let r = c
                    .try_to_crs(to)
                    .unwrap_or_else(|e| panic!("{from:?} -> {to:?}: {e}"));
                assert_eq!(r.value().crs(), to);
            }
        }
    }

    /// A position mostly inside the China box, sometimes straddling its west
    /// or north edge (where the GCJ-02 inverse cannot converge), sometimes
    /// anywhere on the globe.
    fn position() -> impl proptest::strategy::Strategy<Value = (f64, f64)> {
        use proptest::prelude::*;
        prop_oneof![
            3 => (1.0..=55.0_f64, 73.0..=137.0_f64),
            1 => (1.0..=55.0_f64, 71.99..=72.02_f64),
            1 => (55.81..=55.84_f64, 73.0..=137.0_f64),
            1 => (-89.0..=89.0_f64, -180.0..=180.0_f64),
        ]
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(512))]

        /// The documented bound is the sum of the legs' estimates, so A → B
        /// → A lands within the two results' summed `max_error` of where it
        /// started, for every pair of modeled systems.
        #[test]
        fn crs_round_trip_lands_within_the_summed_bound(
            (lat, lon) in position(),
            from in proptest::sample::select(&ALL[..]),
            to in proptest::sample::select(&ALL[..]),
        ) {
            let start = Coordinate::new(lat, lon, from).unwrap();
            let there = start.try_to_crs(to).unwrap();
            let back = there.value().try_to_crs(from).unwrap();
            proptest::prop_assert_eq!(back.value().crs(), from);
            let bound = there.max_error().meters() + back.max_error().meters();
            let gap = haversine_distance(*back.value(), start).unwrap().meters();
            proptest::prop_assert!(gap <= bound, "{from:?} -> {to:?} -> {from:?}: {gap} m > {bound} m");
        }
    }

    /// A BD-09 leg that would carry a latitude past a pole is reported as
    /// outside BD-09's domain, on the direct path and through the hub.
    #[test]
    fn bd09_legs_past_a_pole_are_outside_the_domain() {
        let north = |crs| Coordinate::new(90.0, 0.0, crs).unwrap();
        for from in [Crs::Gcj02, Crs::Wgs84] {
            assert!(matches!(
                north(from).try_to_crs(Crs::Bd09),
                Err(Error::OutsideDomain {
                    operation: "BD-09",
                    ..
                })
            ));
        }
        let south = Coordinate::bd09(-90.0, 0.0).unwrap();
        assert!(matches!(
            south.try_to_crs(Crs::Wgs84),
            Err(Error::OutsideDomain {
                operation: "BD-09 inverse",
                ..
            })
        ));
    }

    /// A refined inverse that cannot converge passes its honest, residual-
    /// carrying bound through `try_to_crs` unchanged.
    #[test]
    fn an_unconverged_inverse_bound_passes_through() {
        let edge = Coordinate::gcj02(40.0, 72.006).unwrap();
        let r = edge.try_to_crs(Crs::Wgs84).unwrap();
        let direct = Gcj02::new(40.0, 72.006).unwrap().to_wgs84_refined();
        assert!(r.max_error().meters() > 100.0, "{}", r.max_error().meters());
        assert_eq!(r.max_error().meters(), direct.max_error().meters());
    }

    /// A GCJ-02 point just outside the box that an inside WGS-84 point also
    /// maps to is returned unchanged, with a bound that covers the inside one.
    #[test]
    fn an_outside_gcj02_point_with_an_inside_preimage_is_not_exact() {
        let origin = Wgs84::new(55.824_77, 130.0).unwrap();
        let gcj = origin.to_gcj02();
        let r = Coordinate::gcj02(gcj.lat(), gcj.lon())
            .unwrap()
            .try_to_crs(Crs::Wgs84)
            .unwrap();
        assert_eq!((r.value().lat(), r.value().lon()), (gcj.lat(), gcj.lon()));
        let off = haversine_distance(
            Wgs84::new(r.value().lat(), r.value().lon()).unwrap(),
            origin,
        )
        .unwrap()
        .meters();
        assert!(
            off > 600.0 && off <= r.max_error().meters(),
            "{off} m vs {}",
            r.max_error().meters()
        );
    }
}
