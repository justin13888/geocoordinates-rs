//! How [`Coordinate::try_to_crs`] carries an orthometric height across a
//! Helmert leg: horizontally as for height 0, the height unchanged, and the
//! bound widened by the omitted height's horizontal effect.

use super::*;
use crate::geodesy::DatumTransform;

/// A GCJ-02 point in Beijing.
const GCJ: (f64, f64) = (39.916_404_281_501_64, 116.410_244_499_169_38);

/// Tokyo datum: the Tokyo Station area, the datum's home ground.
fn tokyo() -> Coordinate {
    Coordinate::new(35.65, 139.73, Crs::Tokyo).unwrap()
}

/// An orthometric height crosses a Helmert leg unchanged: the horizontal
/// position is the 2-D conversion's, and the bound is the 2-D bound widened
/// by the omitted height's effect, once per Helmert leg.
#[test]
fn orthometric_height_crosses_a_helmert_leg_unchanged() {
    let ortho = Height::Orthometric(10.0);
    let gcj = Coordinate::gcj02(GCJ.0, GCJ.1).unwrap();
    let cases = [
        (gcj, Crs::Tokyo, 1.0),
        (gcj, Crs::Nad27, 1.0),
        (gcj, Crs::Pulkovo42, 1.0),
        (
            Coordinate::new(40.0, -100.0, Crs::Nad27).unwrap(),
            Crs::Wgs84,
            1.0,
        ),
        (tokyo(), Crs::Wgs84, 1.0),
        (tokyo(), Crs::Nad27, 2.0),
        (tokyo(), Crs::Bd09, 1.0),
    ];
    for (flat, to, legs) in cases {
        let flat_r = flat.try_to_crs(to).unwrap();
        let r = flat.with_height(ortho).unwrap().try_to_crs(to).unwrap();
        assert_eq!(
            r.value().height(),
            Some(ortho),
            "{:?} -> {to:?}",
            flat.crs()
        );
        assert_eq!(r.value().crs(), to);
        assert_eq!(r.value().lat(), flat_r.value().lat());
        assert_eq!(r.value().lon(), flat_r.value().lon());
        let (bound, flat_bound) = (r.max_error().meters(), flat_r.max_error().meters());
        if flat_bound.is_finite() {
            // Each Helmert leg adds at most about |t|·(|H| + 110 m + |d|) / R,
            // a few centimeters here, and less where the shift is mostly
            // vertical (NAD27 in Nebraska).
            let widening = bound - flat_bound;
            assert!(
                widening > 1e-4 && widening < 0.03 * legs,
                "{:?} -> {to:?}: {widening} m",
                flat.crs()
            );
        } else {
            assert_eq!(bound, f64::INFINITY);
        }
    }
}

/// The widening grows with the orthometric height, as `try_to_crs`
/// documents: at most about `|t| · (|H| + 110 m) / R` in Japan, where the
/// Tokyo ellipsoid sits close to the geoid.
#[test]
fn the_widening_matches_the_documented_estimate() {
    let accuracy = DatumTransform::catalog_to_wgs84(Crs::Tokyo)
        .unwrap()
        .accuracy()
        .unwrap()
        .meters();
    let t = (148f64.powi(2) + 507f64.powi(2) + 685f64.powi(2)).sqrt();
    for h in [0.0, -400.0, 40.0, 10_000.0] {
        let r = tokyo()
            .with_height(Height::Orthometric(h))
            .unwrap()
            .try_to_crs(Crs::Wgs84)
            .unwrap();
        let widening = r.max_error().meters() - accuracy;
        let estimate = t * (f64::abs(h) + 110.0) / 6_371_000.0;
        assert!(
            widening <= estimate * 1.1 && widening >= estimate * 0.3,
            "h = {h}: {widening} m vs ~{estimate} m"
        );
    }
}

/// The span the widening is measured over is `|H| + 110 m + |d|`, with `d`
/// the source ellipsoid's WGS-84 height from a classic datum and 0 from
/// WGS-84, whose ellipsoid the geoid undulation bound is stated against.
#[test]
fn the_span_counts_the_source_ellipsoid_separation_only_off_wgs84() {
    let forward = DatumTransform::catalog_to_wgs84(Crs::Tokyo).unwrap();
    let accuracy = forward.accuracy().unwrap().meters();
    let h = 40.0;
    // The horizontal distance `dt` puts between height 0 and `±span`.
    let effect = |dt: DatumTransform, start: Coordinate, span: f64| {
        let shift = |z| {
            dt.apply(start.with_height(Height::Ellipsoidal(z)).unwrap())
                .unwrap()
        };
        let ground = shift(0.0);
        let far = |z| geodesic_distance(ground, shift(z)).unwrap().meters();
        (far(span).max(far(-span)), ground)
    };
    let (_, surface) = effect(forward, tokyo(), 0.0);
    let Some(Height::Ellipsoidal(d)) = surface.height() else {
        panic!("a 3-D shift keeps its height")
    };
    assert!(d.abs() > 1.0, "{d}");
    let wgs = Coordinate::new(surface.lat(), surface.lon(), Crs::Wgs84).unwrap();
    for (start, to, dt, span) in [
        (tokyo(), Crs::Wgs84, forward, h + 110.0 + d.abs()),
        (wgs, Crs::Tokyo, forward.inverse_first_order(), h + 110.0),
    ] {
        let r = start
            .with_height(Height::Orthometric(h))
            .unwrap()
            .try_to_crs(to)
            .unwrap();
        let (expected, _) = effect(dt, start, span);
        let widening = r.max_error().meters() - accuracy;
        assert!(
            (widening - expected).abs() < 1e-9,
            "{to:?}: {widening} vs {expected}"
        );
    }
}

/// An absurd orthometric height still converts: its horizontal position is
/// the 2-D one, and the bound saturates near the antipodal distance rather
/// than claiming a precision the omitted height cannot support.
#[test]
fn an_absurd_orthometric_height_saturates_the_bound() {
    let r = tokyo()
        .with_height(Height::Orthometric(f64::MAX))
        .unwrap()
        .try_to_crs(Crs::Wgs84)
        .unwrap();
    assert_eq!(r.value().height(), Some(Height::Orthometric(f64::MAX)));
    assert!(r.max_error().meters() > 1.0e7, "{}", r.max_error().meters());
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(512))]

    /// An orthometric height `H` crosses a Helmert leg at the height-0
    /// horizontal position, and the full 3-D shift of every ellipsoidal
    /// height it could stand for (`H + N` on WGS-84, `N` within EGM2008's
    /// range) lands within the widening the leg adds to the bound, in both
    /// directions.
    #[test]
    fn orthometric_height_lands_within_the_widened_bound(
        lat in -85.0..=85.0_f64,
        lon in -180.0..=180.0_f64,
        datum in proptest::sample::select(&[Crs::Nad27, Crs::Tokyo][..]),
        h in -500.0..=9_000.0_f64,
        n in -106.0..=86.0_f64,
    ) {
        let local = Coordinate::new(lat, lon, datum).unwrap();
        // The WGS-84 height `d` of the local ellipsoid's surface here.
        let dt = DatumTransform::catalog_to_wgs84(datum).unwrap();
        let surface = dt.apply(local.with_height(Height::Ellipsoidal(0.0)).unwrap()).unwrap();
        let Some(Height::Ellipsoidal(d)) = surface.height() else { unreachable!() };
        let wgs = Coordinate::new(surface.lat(), surface.lon(), Crs::Wgs84).unwrap();
        for (start, to, true_h) in [(local, Crs::Wgs84, h + n - d), (wgs, datum, h + n)] {
            let flat = start.try_to_crs(to).unwrap();
            let ortho = start.with_height(Height::Orthometric(h)).unwrap().try_to_crs(to).unwrap();
            proptest::prop_assert_eq!(ortho.value().lat(), flat.value().lat());
            proptest::prop_assert_eq!(ortho.value().lon(), flat.value().lon());
            let widening = ortho.max_error().meters() - flat.max_error().meters();
            let full = start.with_height(Height::Ellipsoidal(true_h)).unwrap().try_to_crs(to).unwrap();
            let gap = geodesic_distance(*full.value(), *ortho.value()).unwrap().meters();
            proptest::prop_assert!(gap <= widening, "{:?} -> {to:?}: {gap} m > {widening} m", start.crs());
        }
    }
}
