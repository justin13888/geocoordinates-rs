//! Golden vectors for cross-target determinism (STABILIZATION.md, G58).
//!
//! Every deterministic API family runs over the fixed inputs in `points.txt`.
//! Each family writes its results, `{:?}`-formatted (Rust's own shortest
//! round-trip float formatting, the same on every target), into a transcript,
//! and the transcript's FNV-1a hash must equal the one pinned in `hashes.txt`.
//! CI runs this test on x86_64 Linux, aarch64 macOS and wasm32 (wasmtime), so
//! the three targets agree bit for bit or the job fails, naming the family that
//! drifted.
//!
//! A family whose cargo feature is off is skipped; CI enables every
//! deterministic feature (`index cluster map privacy h3`). The `s2` feature is
//! not deterministic (the `s2` crate calls `std`'s platform maths) and has no
//! family here.
//!
//! An intended change to any output changes its hash: run
//! `cargo test --test golden --features index,cluster,map,privacy,h3 -- --nocapture`
//! and copy the printed lines into `hashes.txt`. `GOLDEN_TRANSCRIPT=<family>`
//! also prints that family's transcript, to see what moved.

use std::fmt::{Debug, Write as _};

use geocoordinates::china::{BaiduMercator, Wgs84};
use geocoordinates::format::{FormatOptions, format};
use geocoordinates::geodesy::{
    Ecef, Enu, GeoBounds, along_track_distance, along_track_distance_spherical,
    cross_track_distance, cross_track_distance_spherical, destination, final_bearing,
    geodesic_distance, haversine_distance, initial_bearing, intermediate, intersection,
    intersection_spherical, midpoint, rhumb_bearing, rhumb_destination, rhumb_distance,
};
use geocoordinates::grids::{Geohash, Maidenhead, Mgrs, MgrsPrecision, PlusCode, Ups, Utm};
use geocoordinates::parse::parse_coordinate;
use geocoordinates::{Coordinate, Crs, Length};

/// The golden inputs, as WGS-84 coordinates.
fn points() -> Vec<Coordinate> {
    include_str!("points.txt")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let mut parts = line.split_whitespace().map(|p| p.parse::<f64>().unwrap());
            let (lat, lon) = (parts.next().unwrap(), parts.next().unwrap());
            Coordinate::wgs84(lat, lon).unwrap()
        })
        .collect()
}

/// A transcript of one API family's results.
#[derive(Default)]
struct Transcript(String);

impl Transcript {
    /// Appends `label` and the `{:?}` form of `value` as one line.
    fn record(&mut self, label: &str, value: impl Debug) {
        writeln!(self.0, "{label}: {value:?}").unwrap();
    }
}

/// 64-bit FNV-1a: small, dependency-free, and the same on every target.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &b| {
        (hash ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn core(points: &[Coordinate]) -> Transcript {
    let mut t = Transcript::default();
    for (i, &c) in points.iter().enumerate() {
        for crs in [
            Crs::Tokyo,
            Crs::Nad27,
            Crs::Pulkovo42,
            Crs::Gcj02,
            Crs::Bd09,
        ] {
            t.record(&format!("{i} to {crs:?}"), c.try_to_crs(crs));
        }
        let text = format(c, FormatOptions::default());
        t.record(&format!("{i} format"), &text);
        if let Ok(text) = text {
            t.record(&format!("{i} parse"), parse_coordinate(&text));
        }
    }
    t
}

fn china(points: &[Coordinate]) -> Transcript {
    let mut t = Transcript::default();
    for (i, &c) in points.iter().enumerate() {
        let wgs = Wgs84::try_from_coordinate(c).unwrap();
        let gcj = wgs.to_gcj02();
        t.record(&format!("{i} gcj02"), gcj);
        t.record(&format!("{i} gcj02 fast"), gcj.to_wgs84_fast());
        t.record(&format!("{i} gcj02 refined"), gcj.to_wgs84_refined());
        let bd = wgs.try_to_bd09();
        t.record(&format!("{i} bd09"), &bd);
        if let Ok(bd) = bd {
            t.record(&format!("{i} bd09 refined"), bd.try_to_wgs84_refined());
            t.record(&format!("{i} bd09 fast"), bd.try_to_gcj02_fast());
            let mercator = BaiduMercator::try_from_bd09(bd);
            t.record(&format!("{i} baidu mercator"), &mercator);
            if let Ok(m) = mercator {
                t.record(&format!("{i} baidu mercator back"), m.try_to_bd09());
            }
        }
    }
    t
}

fn geodesy(points: &[Coordinate]) -> Transcript {
    let mut t = Transcript::default();
    let far = Length::from_meters(1_234_567.0);
    for (i, w) in points.windows(3).enumerate() {
        let (a, b, p) = (w[0], w[1], w[2]);
        t.record(&format!("{i} geodesic"), geodesic_distance(a, b));
        t.record(&format!("{i} initial"), initial_bearing(a, b));
        t.record(&format!("{i} final"), final_bearing(a, b));
        t.record(&format!("{i} haversine"), haversine_distance(a, b));
        t.record(&format!("{i} rhumb"), rhumb_distance(a, b));
        t.record(&format!("{i} rhumb bearing"), rhumb_bearing(a, b));
        t.record(&format!("{i} midpoint"), midpoint(a, b));
        t.record(&format!("{i} intermediate"), intermediate(a, b, 0.25));
        t.record(&format!("{i} destination"), destination(a, 37.0, far));
        t.record(&format!("{i} rhumb dest"), rhumb_destination(a, 37.0, far));
        t.record(&format!("{i} xtrack"), cross_track_distance(p, a, b));
        t.record(&format!("{i} atrack"), along_track_distance(p, a, b));
        t.record(
            &format!("{i} xtrack s"),
            cross_track_distance_spherical(p, a, b),
        );
        t.record(
            &format!("{i} atrack s"),
            along_track_distance_spherical(p, a, b),
        );
        t.record(&format!("{i} cross"), intersection(a, 30.0, b, 300.0));
        t.record(
            &format!("{i} cross s"),
            intersection_spherical(a, 30.0, b, 300.0),
        );
        let ecef = Ecef::try_from_coordinate(a);
        t.record(&format!("{i} ecef"), &ecef);
        if let Ok(ecef) = ecef {
            t.record(
                &format!("{i} ecef back"),
                ecef.try_to_coordinate(Crs::Wgs84),
            );
        }
        let enu = Enu::try_from_coordinate(b, a);
        t.record(&format!("{i} enu"), &enu);
        if let Ok(enu) = enu {
            t.record(&format!("{i} aer"), enu.to_aer());
            t.record(&format!("{i} ned"), enu.to_ned());
            t.record(&format!("{i} enu back"), enu.try_to_coordinate(a));
        }
        let bounds = GeoBounds::from_points([a, b, p]);
        t.record(&format!("{i} bounds"), &bounds);
        if let Ok(bounds) = bounds {
            t.record(&format!("{i} expand"), bounds.expand_by(far));
        }
    }
    t
}

fn grids(points: &[Coordinate]) -> Transcript {
    let mut t = Transcript::default();
    for (i, &c) in points.iter().enumerate() {
        let utm = Utm::try_from_coordinate(c);
        t.record(&format!("{i} utm"), &utm);
        if let Ok(utm) = utm {
            t.record(&format!("{i} utm back"), utm.to_coordinate());
        }
        let ups = Ups::try_from_coordinate(c);
        t.record(&format!("{i} ups"), &ups);
        if let Ok(ups) = ups {
            t.record(&format!("{i} ups back"), ups.to_coordinate());
        }
        let mgrs = Mgrs::try_from_coordinate(c, MgrsPrecision::M1);
        if let Ok(mgrs) = &mgrs {
            t.record(&format!("{i} mgrs"), mgrs.as_str());
            t.record(&format!("{i} mgrs back"), mgrs.to_coordinate());
        } else {
            t.record(&format!("{i} mgrs"), mgrs);
        }
        if let Ok(hash) = Geohash::encode(c, 9) {
            t.record(&format!("{i} geohash"), (hash.as_str(), hash.decode()));
        }
        if let Ok(code) = PlusCode::encode(c, 11) {
            t.record(&format!("{i} plus code"), (code.as_str(), code.decode()));
        }
        if let Ok(locator) = Maidenhead::encode(c, 4) {
            t.record(
                &format!("{i} maidenhead"),
                (locator.as_str(), locator.decode()),
            );
        }
    }
    t
}

#[cfg(feature = "h3")]
fn h3(points: &[Coordinate]) -> Transcript {
    use geocoordinates::dgg::H3Cell;
    let mut t = Transcript::default();
    for (i, &c) in points.iter().enumerate() {
        for resolution in [0, 7, 15] {
            let cell = H3Cell::encode(c, resolution);
            t.record(&format!("{i} h3 {resolution}"), &cell);
            if let Ok(cell) = cell {
                t.record(&format!("{i} h3 {resolution} centre"), cell.decode());
            }
        }
    }
    t
}

#[cfg(feature = "map")]
fn map(points: &[Coordinate]) -> Transcript {
    use geocoordinates::map::{
        Camera, DisplayDatum, Tile, Viewport, WebMercator, display_coordinate, viewport_bounds,
    };
    let mut t = Transcript::default();
    let viewport = Viewport::new(800.0, 600.0, 512.0).unwrap();
    for (i, &c) in points.iter().enumerate() {
        let mercator = WebMercator::from_coordinate(c);
        t.record(&format!("{i} mercator"), mercator);
        t.record(&format!("{i} mercator back"), mercator.to_coordinate());
        let tile = Tile::from_coordinate(c, 12);
        t.record(&format!("{i} tile"), tile.map(Tile::quadkey));
        t.record(
            &format!("{i} gcj02"),
            display_coordinate(c, DisplayDatum::Gcj02),
        );
        let camera = Camera::new(c, 10.5);
        t.record(&format!("{i} camera"), &camera);
        if let Ok(camera) = camera {
            t.record(&format!("{i} view"), viewport_bounds(camera, viewport));
        }
    }
    t
}

#[cfg(feature = "cluster")]
fn cluster(points: &[Coordinate]) -> Transcript {
    use geocoordinates::cluster::{ClusterIndex, centroid, dbscan};
    use geocoordinates::geodesy::GeoBoundsEdges;
    let mut t = Transcript::default();
    t.record("centroid", centroid(points));
    for chunk in points.chunks(5) {
        t.record("chunk centroid", centroid(chunk));
    }
    t.record(
        "dbscan",
        dbscan(points, Length::from_meters(1_500_000.0), 2),
    );
    let index = ClusterIndex::new(points.iter().copied(), Default::default()).unwrap();
    let world = GeoBounds::from_edges(GeoBoundsEdges {
        south: -90.0,
        west: -180.0,
        north: 90.0,
        east: 180.0,
        crs: Crs::Wgs84,
    })
    .unwrap();
    for zoom in [0, 3, 6, 9] {
        t.record(&format!("clusters {zoom}"), index.clusters(world, zoom));
    }
    t
}

#[cfg(feature = "privacy")]
fn privacy(points: &[Coordinate]) -> Transcript {
    use geocoordinates::privacy::{Precision, coarsen};
    let mut t = Transcript::default();
    let precisions = [
        Precision::geohash(6).unwrap(),
        Precision::at_least(Length::from_meters(2_000.0)).unwrap(),
    ];
    for (i, &c) in points.iter().enumerate() {
        for &precision in &precisions {
            t.record(&format!("{i} {precision:?}"), coarsen(c, precision));
        }
    }
    t
}

/// Coarsening to H3 cells, its own family so `privacy` hashes the same
/// whether or not the `h3` feature is on.
#[cfg(all(feature = "privacy", feature = "h3"))]
fn privacy_h3(points: &[Coordinate]) -> Transcript {
    use geocoordinates::privacy::{Precision, coarsen};
    let mut t = Transcript::default();
    let precision = Precision::h3(7).unwrap();
    for (i, &c) in points.iter().enumerate() {
        t.record(&format!("{i} {precision:?}"), coarsen(c, precision));
    }
    t
}

#[test]
fn golden_hashes_match_the_pins() {
    let points = points();
    #[allow(unused_mut, reason = "pushed to only when a feature family is on")]
    let mut families: Vec<(&str, Transcript)> = vec![
        ("core", core(&points)),
        ("china", china(&points)),
        ("geodesy", geodesy(&points)),
        ("grids", grids(&points)),
    ];
    #[cfg(feature = "h3")]
    families.push(("h3", h3(&points)));
    #[cfg(feature = "map")]
    families.push(("map", map(&points)));
    #[cfg(feature = "cluster")]
    families.push(("cluster", cluster(&points)));
    #[cfg(feature = "privacy")]
    families.push(("privacy", privacy(&points)));
    #[cfg(all(feature = "privacy", feature = "h3"))]
    families.push(("privacy_h3", privacy_h3(&points)));

    let pins: Vec<(&str, &str)> = include_str!("hashes.txt")
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.split_once(' ').expect("`family hash` per line"))
        .collect();
    let show = std::env::var("GOLDEN_TRANSCRIPT").ok();
    let mut actual = String::new();
    let mut drifted = Vec::new();
    for (family, transcript) in &families {
        let hash = format!("{:016x}", fnv1a(transcript.0.as_bytes()));
        writeln!(actual, "{family} {hash}").unwrap();
        if show.as_deref() == Some(family) {
            println!("{}", transcript.0);
        }
        match pins.iter().find(|(name, _)| name == family) {
            Some((_, pin)) if *pin == hash => {}
            _ => drifted.push(*family),
        }
    }
    println!("{actual}");
    assert!(
        drifted.is_empty(),
        "golden families drifted: {drifted:?}; the hashes this target computes:\n{actual}"
    );
}
