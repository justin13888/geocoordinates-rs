//! The south-west corner of an MGRS square.

use super::Mgrs;
use crate::coord::Coordinate;

impl Mgrs {
    /// The square's south-west corner: the point its digits name, with none of
    /// the half-square offset [`Mgrs::to_coordinate`] adds to reach the center.
    ///
    /// South and west are the **grid's**: a square is aligned with eastings and
    /// northings, not with parallels and meridians, so it is no latitude /
    /// longitude box, and another of its corners may lie a little further south
    /// or west. In a polar (UPS) square grid north is the direction of the 180°
    /// meridian from the north pole, and of the prime meridian from the south
    /// pole.
    ///
    /// The corner is found by the inverse projection alone, within about 10 nm,
    /// so it is returned bare, not as an [`Approx`](crate::Approx): it is a
    /// corner of the square, not an estimate of the point the square was made
    /// from. Encoding it may name a neighboring square, since the corner lies on
    /// the edge between them. The corner is the nominal square's even where the
    /// grid-zone designator truncates it, and then lies outside the designator.
    ///
    /// ```
    /// use geocoordinates::Coordinate;
    /// use geocoordinates::grids::{Mgrs, Utm, UtmHemisphere::North};
    ///
    /// // 18TWL 83 07 is the 1 km square from 583 000 m E, 4 507 000 m N.
    /// let corner = Mgrs::parse("18TWL8307")?.south_west();
    /// assert_eq!(corner, Utm::new(18, North, 583_000.0, 4_507_000.0)?.to_coordinate());
    /// # Ok::<(), geocoordinates::Error>(())
    /// ```
    #[must_use]
    pub fn south_west(&self) -> Coordinate {
        self.corner.coordinate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grids::{MgrsPrecision, Ups, Utm, UtmHemisphere};
    use crate::test_support::assert_close;

    fn corner(reference: &str) -> Coordinate {
        Mgrs::parse(reference).unwrap().south_west()
    }

    #[test]
    fn is_the_grid_position_the_digits_name() {
        let utm = |zone, hemisphere, easting, northing| {
            Utm::new(zone, hemisphere, easting, northing)
                .unwrap()
                .to_coordinate()
        };
        use UtmHemisphere::{North, South};
        assert_eq!(corner("18TWL"), utm(18, North, 500_000.0, 4_500_000.0));
        assert_eq!(corner("18TWL80"), utm(18, North, 580_000.0, 4_500_000.0));
        assert_eq!(
            corner("18TWL8395907350"),
            utm(18, North, 583_959.0, 4_507_350.0)
        );
        assert_eq!(
            corner("56HLH3490052288"),
            utm(56, South, 334_900.0, 6_252_288.0)
        );
        let ups = |hemisphere, easting, northing| {
            Ups::new(hemisphere, easting, northing)
                .unwrap()
                .to_coordinate()
        };
        // The false origin is the pole, and the corner of ZAH.
        assert_eq!(corner("ZAH"), ups(North, 2_000_000.0, 2_000_000.0));
        assert_eq!(corner("ZAH").lat(), 90.0);
        assert_eq!(corner("BCS7781"), ups(South, 2_277_000.0, 2_481_000.0));
    }

    #[test]
    fn is_half_a_square_from_the_center_in_every_precision() {
        let nyc = Coordinate::wgs84(40.7128, -74.006).unwrap();
        for precision in [
            MgrsPrecision::Km100,
            MgrsPrecision::Km10,
            MgrsPrecision::Km1,
            MgrsPrecision::M100,
            MgrsPrecision::M10,
            MgrsPrecision::M1,
        ] {
            let mgrs = Mgrs::try_from_coordinate(nyc, precision).unwrap();
            let grid = |at| Utm::try_from_coordinate(at).unwrap();
            let (center, sw) = (grid(*mgrs.to_coordinate().value()), grid(mgrs.south_west()));
            let half = precision.side().meters() / 2.0;
            assert_close(center.easting_m() - sw.easting_m(), half, 1e-7);
            assert_close(center.northing_m() - sw.northing_m(), half, 1e-7);
        }
    }

    #[test]
    fn of_a_truncated_square_is_the_nominal_corner() {
        // 01NAA starts at 100 km easting, far west of zone 1's 180° edge, so
        // its corner is in zone 60's longitudes.
        let sw = corner("01NAA");
        assert_eq!(sw.lat(), 0.0);
        assert!((179.0..180.0).contains(&sw.lon()), "{sw:?}");
        // A square across 84°N starts south of the cap.
        let cap = Coordinate::wgs84(84.0, 0.0).unwrap();
        let mgrs = Mgrs::try_from_coordinate(cap, MgrsPrecision::Km100).unwrap();
        assert!(mgrs.south_west().lat() < 84.0);
    }
}
