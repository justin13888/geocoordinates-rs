//! Karney–Krüger `n`-series of an ellipsoid, shared by the transverse Mercator
//! projection ([`grids::utm`](crate::grids::utm)) and the ellipsoidal rhumb
//! lines ([`rhumb`](super::rhumb)).
//!
//! Every series is in the third flattening `n = f / (2 − f)`, truncated at
//! `n⁶` (Karney 2011, "Transverse Mercator with an accuracy of a few
//! nanometers", eqs. 35–36; the `δ` series is `C[φ, χ]` of Karney 2024, "On
//! auxiliary latitudes"). For the ellipsoids this crate names, `n⁷ < 10⁻¹⁹`, so
//! the truncation is below `f64` round-off.
//!
//! The latitudes involved:
//!
//! - the **isometric latitude** `ψ = asinh(tan φ) − e·atanh(e·sin φ)`, the
//!   Mercator northing on a unit sphere, in which a rhumb line is straight;
//! - the **conformal latitude** `χ = gd(ψ) = atan(sinh ψ)`;
//! - the **rectifying latitude** `μ = M(φ) / A`, the meridian arc `M` from the
//!   equator in units of the rectifying radius `A`, so `A·π/2` is the quarter
//!   meridian.

use crate::geodesy::Ellipsoid;

/// The power of `n` every series is truncated at, and so its number of terms.
const ORDER: usize = 6;

/// The truncated Krüger series of one ellipsoid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct KrugerSeries {
    /// Third flattening `n = f / (2 − f)`.
    pub(crate) n: f64,
    /// Rectifying radius `A = a/(1+n)·(1 + n²/4 + n⁴/64 + n⁶/256)`, in
    /// meters.
    pub(crate) rect_a: f64,
    /// Conformal → rectifying coefficients α₁..α₆ (the transverse Mercator
    /// forward series).
    pub(crate) alpha: [f64; ORDER],
    /// Rectifying → conformal coefficients β₁..β₆ (the transverse Mercator
    /// inverse series).
    pub(crate) beta: [f64; ORDER],
    /// Conformal → geodetic latitude coefficients δ₁..δ₆.
    pub(crate) delta: [f64; ORDER],
}

impl KrugerSeries {
    /// The series of the WGS-84 ellipsoid, evaluated at compile time.
    pub(crate) const WGS84: KrugerSeries = KrugerSeries::new(Ellipsoid::WGS84);

    /// The series of `ellipsoid`.
    pub(crate) const fn new(ellipsoid: Ellipsoid) -> KrugerSeries {
        let f = ellipsoid.flattening();
        let n = f / (2.0 - f);
        let n2 = n * n;
        let n3 = n2 * n;
        let n4 = n3 * n;
        let n5 = n4 * n;
        let n6 = n5 * n;
        KrugerSeries {
            n,
            rect_a: (ellipsoid.semi_major().meters() / (1.0 + n))
                * (1.0 + n2 / 4.0 + n4 / 64.0 + n6 / 256.0),
            alpha: [
                0.5 * n - 2.0 / 3.0 * n2 + 5.0 / 16.0 * n3 + 41.0 / 180.0 * n4 - 127.0 / 288.0 * n5
                    + 7891.0 / 37_800.0 * n6,
                13.0 / 48.0 * n2 - 3.0 / 5.0 * n3 + 557.0 / 1440.0 * n4 + 281.0 / 630.0 * n5
                    - 1_983_433.0 / 1_935_360.0 * n6,
                61.0 / 240.0 * n3 - 103.0 / 140.0 * n4
                    + 15_061.0 / 26_880.0 * n5
                    + 167_603.0 / 181_440.0 * n6,
                49_561.0 / 161_280.0 * n4 - 179.0 / 168.0 * n5 + 6_601_661.0 / 7_257_600.0 * n6,
                34_729.0 / 80_640.0 * n5 - 3_418_889.0 / 1_995_840.0 * n6,
                212_378_941.0 / 319_334_400.0 * n6,
            ],
            beta: [
                0.5 * n - 2.0 / 3.0 * n2 + 37.0 / 96.0 * n3 - 1.0 / 360.0 * n4 - 81.0 / 512.0 * n5
                    + 96_199.0 / 604_800.0 * n6,
                1.0 / 48.0 * n2 + 1.0 / 15.0 * n3 - 437.0 / 1440.0 * n4 + 46.0 / 105.0 * n5
                    - 1_118_711.0 / 3_870_720.0 * n6,
                17.0 / 480.0 * n3 - 37.0 / 840.0 * n4 - 209.0 / 4480.0 * n5
                    + 5569.0 / 90_720.0 * n6,
                4397.0 / 161_280.0 * n4 - 11.0 / 504.0 * n5 - 830_251.0 / 7_257_600.0 * n6,
                4583.0 / 161_280.0 * n5 - 108_847.0 / 3_991_680.0 * n6,
                20_648_693.0 / 638_668_800.0 * n6,
            ],
            delta: [
                2.0 * n - 2.0 / 3.0 * n2 - 2.0 * n3 + 116.0 / 45.0 * n4 + 26.0 / 45.0 * n5
                    - 2854.0 / 675.0 * n6,
                7.0 / 3.0 * n2 - 8.0 / 5.0 * n3 - 227.0 / 45.0 * n4
                    + 2704.0 / 315.0 * n5
                    + 2323.0 / 945.0 * n6,
                56.0 / 15.0 * n3 - 136.0 / 35.0 * n4 - 1262.0 / 105.0 * n5 + 73_814.0 / 2835.0 * n6,
                4279.0 / 630.0 * n4 - 332.0 / 35.0 * n5 - 399_572.0 / 14_175.0 * n6,
                4174.0 / 315.0 * n5 - 144_838.0 / 6237.0 * n6,
                601_676.0 / 22_275.0 * n6,
            ],
        }
    }

    /// First eccentricity `e = 2√n / (1 + n)`.
    pub(crate) fn eccentricity(self) -> f64 {
        2.0 * self.n.sqrt() / (1.0 + self.n)
    }

    /// `tan χ = sinh ψ` of geodetic latitude `phi` (radians). Finite, if huge,
    /// at a pole, as `π/2` is not an `f64`.
    pub(crate) fn conformal_tan(self, phi: f64) -> f64 {
        libm::sinh(self.isometric_latitude(phi))
    }

    /// Isometric latitude `ψ` of geodetic latitude `phi` (radians), finite and
    /// accurate up to a pole (`asinh(tan φ)` keeps its precision there, where
    /// `atanh(sin φ)` does not).
    pub(crate) fn isometric_latitude(self, phi: f64) -> f64 {
        let e = self.eccentricity();
        libm::asinh(libm::tan(phi)) - e * libm::atanh(e * libm::sin(phi))
    }

    /// Geodetic latitude of conformal latitude `chi` (radians).
    ///
    /// The `δ_j sin 2jχ` terms are summed first and then added to `chi`.
    /// The UTM inverse used to add each term to `chi` in turn. That order can
    /// round to a different last bit, at most a few ulps of the latitude
    /// (`geodetic_from_conformal_matches_the_term_by_term_order` bounds it).
    /// That is under 1e-15 rad, or a few nanometres on the ground.
    /// This one shared helper is used instead of keeping the old order.
    pub(crate) fn geodetic_from_conformal(self, chi: f64) -> f64 {
        chi + sum_sin(self.delta, chi)
    }

    /// Rectifying latitude `μ` of conformal latitude `chi` (radians).
    pub(crate) fn rectifying_from_conformal(self, chi: f64) -> f64 {
        chi + sum_sin(self.alpha, chi)
    }

    /// Conformal latitude of rectifying latitude `mu` (radians).
    pub(crate) fn conformal_from_rectifying(self, mu: f64) -> f64 {
        mu - sum_sin(self.beta, mu)
    }

    /// Transverse Mercator forward series (Karney 2011, eq. 11): the
    /// rectifying-plane `(ξ, η)` of the conformal-sphere `(ξ', η')`, with
    /// `ξ = ξ' + Σⱼ αⱼ sin(2jξ') cosh(2jη')` and
    /// `η = η' + Σⱼ αⱼ cos(2jξ') sinh(2jη')`.
    pub(crate) fn tm_from_conformal(self, xi_p: f64, eta_p: f64) -> (f64, f64) {
        sum_complex(self.alpha, 1.0, xi_p, eta_p)
    }

    /// Transverse Mercator inverse series (Karney 2011, eq. 15): the
    /// conformal-sphere `(ξ', η')` of the rectifying-plane `(ξ, η)`, with
    /// `ξ' = ξ − Σⱼ βⱼ sin(2jξ) cosh(2jη)` and
    /// `η' = η − Σⱼ βⱼ cos(2jξ) sinh(2jη)`.
    pub(crate) fn conformal_from_tm(self, xi: f64, eta: f64) -> (f64, f64) {
        sum_complex(self.beta, -1.0, xi, eta)
    }
}

/// `(ξ + s·Σⱼ cⱼ sin(2jξ) cosh(2jη), η + s·Σⱼ cⱼ cos(2jξ) sinh(2jη))` for
/// `j = 1..=ORDER`, accumulated term by term onto `(ξ, η)`; `sign` (`s`) is `±1`.
fn sum_complex(coefficients: [f64; ORDER], sign: f64, xi: f64, eta: f64) -> (f64, f64) {
    let (mut out_xi, mut out_eta) = (xi, eta);
    for (j, c) in (1u8..).zip(coefficients) {
        let k = 2.0 * f64::from(j);
        let c = sign * c;
        out_xi += c * libm::sin(k * xi) * libm::cosh(k * eta);
        out_eta += c * libm::cos(k * xi) * libm::sinh(k * eta);
    }
    (out_xi, out_eta)
}

/// `Σⱼ cⱼ · sin(2jx)` for `j = 1..=ORDER`.
fn sum_sin(coefficients: [f64; ORDER], x: f64) -> f64 {
    let mut sum = 0.0;
    for (j, c) in (1u8..).zip(coefficients) {
        sum += c * libm::sin(2.0 * f64::from(j) * x);
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_close;
    use core::f64::consts::FRAC_PI_2;

    #[test]
    fn wgs84_constants() {
        let s = KrugerSeries::WGS84;
        // Third flattening and rectifying radius of WGS-84 (Karney 2011, §2).
        assert_close(s.n, 0.001_679_220_386_383_705, 1e-18);
        assert_close(s.rect_a, 6_367_449.145_823_416, 1e-6);
        assert_close(s.eccentricity(), 0.081_819_190_842_621_49, 1e-15);
    }

    #[test]
    fn rectifying_and_conformal_latitudes_invert_each_other() {
        let s = KrugerSeries::new(Ellipsoid::BESSEL_1841);
        for deg in [-89.0, -45.0, -10.0, 0.0, 33.0, 60.0, 89.9] {
            let chi = f64::to_radians(deg);
            let mu = s.rectifying_from_conformal(chi);
            assert_close(s.conformal_from_rectifying(mu), chi, 1e-13);
        }
        // The quarter meridian sits at μ = χ = π/2.
        assert_close(s.rectifying_from_conformal(FRAC_PI_2), FRAC_PI_2, 1e-15);
    }

    #[test]
    fn isometric_latitude_matches_the_conformal_tangent() {
        let s = KrugerSeries::WGS84;
        for deg in [-80.0, -30.0, 0.0, 15.0, 45.0, 85.0] {
            let phi = f64::to_radians(deg);
            assert_close(s.isometric_latitude(phi).sinh(), s.conformal_tan(phi), 1e-9);
        }
        // 45°N on WGS-84: ψ = asinh(1) − e·atanh(e/√2).
        let e = s.eccentricity();
        assert_close(
            s.isometric_latitude(f64::to_radians(45.0)),
            1.0_f64.asinh() - e * (e * core::f64::consts::FRAC_1_SQRT_2).atanh(),
            1e-15,
        );
        // The geodetic latitude of a conformal latitude round-trips.
        let phi = f64::to_radians(52.0);
        let chi = s.conformal_tan(phi).atan();
        assert_close(s.geodetic_from_conformal(chi), phi, 1e-13);
    }

    #[test]
    fn geodetic_from_conformal_matches_the_term_by_term_order() {
        // The UTM inverse used to add each term to `chi` in turn. The shared
        // helper sums the terms first, so the two may differ in the last
        // bits, but by no more than a few ulps of the latitude.
        let s = KrugerSeries::WGS84;
        let term_by_term = |chi: f64| {
            let mut lat = chi;
            for (j, c) in (1u8..).zip(&s.delta) {
                lat += c * (2.0 * f64::from(j) * chi).sin();
            }
            lat
        };
        for i in -9000..=9000 {
            let chi = f64::to_radians(f64::from(i) / 100.0);
            let old = term_by_term(chi);
            let new = s.geodetic_from_conformal(chi);
            assert!(
                (new - old).abs() <= 4.0 * f64::EPSILON * old.abs(),
                "chi = {chi}: {new} vs {old}"
            );
        }
    }
}
