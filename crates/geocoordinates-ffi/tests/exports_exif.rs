//! Calls every EXIF / XMP FFI export with an asserted value, including the failures
//! each one documents, and pins that every field crosses the boundary.

use geocoordinates_ffi::*;

fn whole(numerator: u32) -> ExifRational {
    ExifRational::Unsigned {
        numerator,
        denominator: 1,
    }
}

fn dms(degrees: u32, minutes: u32, seconds: u32) -> Option<ExifDms> {
    Some(ExifDms {
        degrees: whole(degrees),
        minutes: whole(minutes),
        seconds: whole(seconds),
    })
}

fn text(value: &str) -> Option<String> {
    Some(value.to_string())
}

const STRICT: ExifOptions = ExifOptions {
    null_island: NullIslandPolicy::Reject,
    invalid_auxiliary: AuxiliaryTagPolicy::Reject,
};
const LENIENT: ExifOptions = ExifOptions {
    null_island: NullIslandPolicy::Accept,
    invalid_auxiliary: AuxiliaryTagPolicy::Reject,
};
const DROP: ExifOptions = ExifOptions {
    null_island: NullIslandPolicy::Accept,
    invalid_auxiliary: AuxiliaryTagPolicy::Drop,
};

fn full_ifd() -> ExifGps {
    ExifGps {
        latitude: dms(35, 30, 0),
        latitude_ref: text("S"),
        longitude: dms(139, 45, 0),
        longitude_ref: text("E"),
        altitude: Some(ExifRational::Signed {
            numerator: 25,
            denominator: 2,
        }),
        altitude_ref: Some(1),
        map_datum: text("TOKYO"),
        h_positioning_error: Some(whole(9)),
        dop: Some(whole(2)),
        date_stamp: text("2024:02:29"),
        time_stamp: Some(ExifTime {
            hours: whole(12),
            minutes: whole(34),
            seconds: whole(56),
        }),
        img_direction: Some(whole(90)),
        img_direction_ref: text("M"),
        speed: Some(whole(36)),
        speed_ref: text("K"),
        track: Some(whole(180)),
        track_ref: text("T"),
        exif_version: text("0300"),
    }
}

fn full_xmp() -> XmpGps {
    XmpGps {
        latitude: text("35,30.0S"),
        longitude: text("139,45,0E"),
        altitude: text("25/2"),
        altitude_ref: text("1"),
        map_datum: text("TOKYO"),
        h_positioning_error: text("9"),
        dop: text("2"),
        time_stamp: text("2024-02-29T12:34:56Z"),
        img_direction: text("90/1"),
        img_direction_ref: text("M"),
        speed: text("36"),
        speed_ref: text("K"),
        track: text("180"),
        track_ref: text("T"),
        exif_version: text("0300"),
    }
}

fn assert_full(capture: &CaptureGeo) {
    let coord = &capture.fix.coord;
    assert_eq!((coord.lat, coord.lon), (-35.5, 139.75));
    assert_eq!(coord.crs, Crs::Tokyo);
    assert_eq!(coord.height, Some(Height::Ellipsoidal { meters: -12.5 }));
    let accuracy = capture.fix.accuracy.as_ref().unwrap();
    assert_eq!(accuracy.kind, AccuracyKind::Bound);
    assert_eq!(accuracy.horizontal_m, Some(9.0));
    let expected = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_709_210_096);
    assert_eq!(capture.fix.timestamp, Some(expected));
    assert_eq!(
        capture.direction,
        Some(NorthBearing {
            bearing_deg: 90.0,
            reference: Some(NorthReference::Magnetic),
        })
    );
    assert_eq!(capture.speed_mps, Some(10.0));
    assert_eq!(
        capture.track,
        Some(NorthBearing {
            bearing_deg: 180.0,
            reference: Some(NorthReference::True),
        })
    );
    assert_eq!(capture.dop, Some(2.0));
    assert_eq!(capture.dropped, []);
}

#[test]
fn a_speed_without_its_ref_crosses_as_dropped() {
    let gps = ExifGps {
        speed_ref: None,
        ..full_ifd()
    };
    let capture = parse_exif(gps).unwrap();
    assert_eq!(capture.speed_mps, None);
    assert_eq!(
        capture.dropped,
        [DroppedTag {
            tag: AuxiliaryTag::Speed,
            reason: DropReason::MissingRef,
        }]
    );
}

#[test]
fn parse_exif_carries_every_tag() {
    assert_full(&parse_exif(full_ifd()).unwrap());
}

#[test]
fn parse_xmp_carries_every_property() {
    assert_full(&parse_xmp(full_xmp()).unwrap());
}

#[test]
fn the_altitude_ref_is_read_by_the_exif_version() {
    let sea = |meters| Some(Height::Orthometric { meters });
    let ellipsoid = |meters| Some(Height::Ellipsoidal { meters });
    for (code, older, newer) in [
        (None, sea(12.5), ellipsoid(12.5)),
        (Some(0), sea(12.5), ellipsoid(12.5)),
        (Some(1), sea(-12.5), ellipsoid(-12.5)),
        (Some(2), None, sea(12.5)),
        (Some(3), None, sea(-12.5)),
    ] {
        for (version, height) in [(None, older), (text("0232"), older), (text("0300"), newer)] {
            let ifd = ExifGps {
                altitude_ref: code,
                exif_version: version.clone(),
                ..full_ifd()
            };
            let xmp = XmpGps {
                altitude_ref: code.map(|code| code.to_string()),
                exif_version: version,
                ..full_xmp()
            };
            for result in [parse_exif(ifd), parse_xmp(xmp)] {
                match (result, height) {
                    (Ok(capture), Some(_)) => assert_eq!(capture.fix.coord.height, height),
                    (Err(GeoError::InvalidValue { field, .. }), None) => {
                        assert_eq!(field, "altitude_ref");
                    }
                    (other, _) => panic!("{code:?}: {other:?}"),
                }
            }
        }
    }
}

#[test]
fn exif_options_default_mirrors_the_core_default() {
    assert_eq!(exif_options_default(), LENIENT);
    // The defaults are what `parse_exif` / `parse_xmp` apply.
    assert_eq!(
        parse_exif_with(full_ifd(), exif_options_default()).unwrap(),
        parse_exif(full_ifd()).unwrap()
    );
    assert_eq!(
        parse_xmp_with(full_xmp(), exif_options_default()).unwrap(),
        parse_xmp(full_xmp()).unwrap()
    );
}

#[test]
fn parse_exif_with_applies_the_null_island_policy() {
    let null_island = ExifGps {
        latitude: dms(0, 0, 0),
        latitude_ref: text("N"),
        longitude: dms(0, 0, 0),
        longitude_ref: text("E"),
        ..ExifGps::default()
    };
    assert!(parse_exif_with(null_island.clone(), LENIENT).is_ok());
    assert!(matches!(
        parse_exif_with(null_island, STRICT),
        Err(GeoError::Parse {
            kind: ParseErrorKind::NoFix,
            ..
        })
    ));
}

#[test]
fn parse_xmp_with_applies_the_null_island_policy() {
    let null_island = XmpGps {
        latitude: text("0,0.0N"),
        longitude: text("0,0.0E"),
        ..XmpGps::default()
    };
    assert!(parse_xmp_with(null_island.clone(), LENIENT).is_ok());
    assert!(matches!(
        parse_xmp_with(null_island, STRICT),
        Err(GeoError::Parse {
            kind: ParseErrorKind::NoFix,
            ..
        })
    ));
}

#[test]
fn drop_keeps_the_position_past_an_invalid_auxiliary_tag() {
    let unset = Some(ExifRational::Unsigned {
        numerator: 0,
        denominator: 0,
    });
    let gps = ExifGps {
        altitude: unset,
        ..full_ifd()
    };
    assert!(matches!(
        parse_exif_with(gps.clone(), LENIENT),
        Err(GeoError::InvalidValue { field, .. }) if field == "altitude"
    ));
    let capture = parse_exif_with(gps, DROP).unwrap();
    assert!((capture.fix.coord.lat + 35.5).abs() < 1e-9);
    assert_eq!(capture.fix.coord.height, None);
    assert_eq!(
        capture.dropped,
        [DroppedTag {
            tag: AuxiliaryTag::Altitude,
            reason: DropReason::ZeroDenominator,
        }]
    );
    let notes = capture.fix.source.unwrap().notes;
    assert!(
        notes.iter().any(|n| n.starts_with("GPSAltitude")),
        "{notes:?}"
    );

    let xmp = XmpGps {
        dop: text("0/0"),
        ..full_xmp()
    };
    assert!(parse_xmp_with(xmp.clone(), LENIENT).is_err());
    let capture = parse_xmp_with(xmp, DROP).unwrap();
    assert_eq!(capture.dop, None);
    assert!(capture.fix.coord.height.is_some(), "a valid tag is kept");
    assert_eq!(
        capture.dropped,
        [DroppedTag {
            tag: AuxiliaryTag::Dop,
            reason: DropReason::ZeroDenominator,
        }]
    );

    let bad_position = ExifGps {
        latitude_ref: text("X"),
        ..full_ifd()
    };
    assert!(matches!(
        parse_exif_with(bad_position, DROP),
        Err(GeoError::InvalidValue { field, .. }) if field == "latitude_ref"
    ));
}

#[test]
fn errors_cross_with_their_tag_and_kind() {
    let zero = ExifGps {
        altitude: Some(ExifRational::Unsigned {
            numerator: 1,
            denominator: 0,
        }),
        ..full_ifd()
    };
    assert!(matches!(
        parse_exif(zero),
        Err(GeoError::InvalidValue { field, .. }) if field == "altitude"
    ));
    assert!(matches!(
        parse_exif(ExifGps::default()),
        Err(GeoError::Parse {
            kind: ParseErrorKind::NoFix,
            ..
        })
    ));
    let garbled = XmpGps {
        latitude: text("nowhere"),
        ..full_xmp()
    };
    assert!(matches!(
        parse_xmp(garbled),
        Err(GeoError::Parse {
            kind: ParseErrorKind::Syntax,
            ..
        })
    ));
}

#[test]
fn china_ambiguity_crosses_on_the_source() {
    let beijing = XmpGps {
        latitude: text("39,54.0N"),
        longitude: text("116,24.0E"),
        ..XmpGps::default()
    };
    let source = parse_xmp(beijing).unwrap().fix.source.unwrap();
    assert_eq!(source.datum_ambiguity, Some(DatumAmbiguity::PossiblyGcj02));
}
