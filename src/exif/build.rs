//! The tag interpretation shared by the IFD and XMP paths: both reduce their input
//! to [`Tags`], so one set of rules decides both.

use std::time::{Duration, SystemTime};

use super::{
    AuxiliaryTagPolicy, CaptureGeo, ExifOptions, NorthBearing, NorthReference, NullIslandPolicy,
    no_fix,
};
use crate::china::outside_china_box;
use crate::coord::{Coordinate, Crs, Height};
use crate::fix::{Accuracy, AccuracyKind, Confidence, DatumAmbiguity, Fix, RawSource};
use crate::units::{Length, LengthUnit, days_from_civil};
use crate::{Error, Result};

/// Confidence when `GPSMapDatum` did not name a datum and WGS-84 was assumed.
const CONFIDENCE_DATUM_ASSUMED: Confidence = Confidence::from_constant(0.7);

const KMH_TO_MPS: f64 = LengthUnit::Kilometer.meters_per_unit() / 3600.0;
const MPH_TO_MPS: f64 = LengthUnit::Mile.meters_per_unit() / 3600.0;
const KNOT_TO_MPS: f64 = LengthUnit::NauticalMile.meters_per_unit() / 3600.0;

/// An auxiliary value / Ref pair: the value [`CaptureGeo`] leaves out when the pair
/// is dropped. Each names the pair by its value tag, so `Altitude` covers both
/// `GPSAltitude` and `GPSAltitudeRef`, and the [`DropReason`] says which half
/// failed. The exception is an `exif_version` that is not four digits, which is in
/// neither half: it drops `Altitude` as [`DropReason::Unreadable`], as an unreadable
/// XMP `GPSAltitude` does, and only the `fix.source.notes` entry tells the two apart.
///
/// ```
/// use geocoordinates::exif::{
///     AuxiliaryTag, AuxiliaryTagPolicy, CaptureGeo, DropReason, ExifGps, ExifOptions,
/// };
///
/// let mut gps = ExifGps::default();
/// let zero = (0_u32, 1_u32).into();
/// gps.latitude = Some([(10_u32, 1_u32).into(), zero, zero]);
/// gps.latitude_ref = Some("N".to_string());
/// gps.longitude = Some([(20_u32, 1_u32).into(), zero, zero]);
/// gps.longitude_ref = Some("E".to_string());
/// gps.track = Some((361_u32, 1_u32).into());
///
/// let lenient = ExifOptions::default().with_invalid_auxiliary(AuxiliaryTagPolicy::Drop);
/// let capture = CaptureGeo::from_exif_with(&gps, lenient)?;
/// assert_eq!(capture.dropped[0].tag, AuxiliaryTag::Track);
/// assert_eq!(capture.dropped[0].reason, DropReason::OutOfRange);
/// # Ok::<(), geocoordinates::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum AuxiliaryTag {
    /// `GPSAltitude` / `GPSAltitudeRef`: the height of [`CaptureGeo::fix`]'s coordinate.
    Altitude,
    /// `GPSHPositioningError`: [`CaptureGeo::fix`]'s accuracy.
    HPositioningError,
    /// `GPSDOP`: [`CaptureGeo::dop`].
    Dop,
    /// `GPSTimeStamp` (with `GPSDateStamp`): [`CaptureGeo::fix`]'s timestamp.
    TimeStamp,
    /// `GPSImgDirection` / `GPSImgDirectionRef`: [`CaptureGeo::direction`].
    ImgDirection,
    /// `GPSSpeed` / `GPSSpeedRef`: [`CaptureGeo::speed_mps`].
    Speed,
    /// `GPSTrack` / `GPSTrackRef`: [`CaptureGeo::track`].
    Track,
}

impl AuxiliaryTag {
    /// The EXIF tag names a drop note starts with.
    const fn note_label(self) -> &'static str {
        match self {
            Self::Altitude => "GPSAltitude/GPSAltitudeRef",
            Self::HPositioningError => "GPSHPositioningError",
            Self::Dop => "GPSDOP",
            Self::TimeStamp => "GPSTimeStamp",
            Self::ImgDirection => "GPSImgDirection/GPSImgDirectionRef",
            Self::Speed => "GPSSpeed/GPSSpeedRef",
            Self::Track => "GPSTrack/GPSTrackRef",
        }
    }
}

/// Why an [`AuxiliaryTag`] was left out of a [`CaptureGeo`].
///
/// Every reason but [`MissingRef`](Self::MissingRef) is an invalid tag, dropped only
/// under [`AuxiliaryTagPolicy::Drop`]; under [`AuxiliaryTagPolicy::Reject`] the same
/// tag fails the conversion instead.
///
/// ```
/// use geocoordinates::exif::{AuxiliaryTag, CaptureGeo, DropReason, XmpGps};
///
/// let mut gps = XmpGps::default();
/// gps.latitude = Some("10,0.0N".to_string());
/// gps.longitude = Some("20,0.0E".to_string());
/// gps.speed = Some("12".to_string());
///
/// // A speed with no unit is left out under either policy.
/// let capture = CaptureGeo::from_xmp(&gps)?;
/// assert_eq!(capture.speed_mps, None);
/// assert_eq!(capture.dropped[0].tag, AuxiliaryTag::Speed);
/// assert_eq!(capture.dropped[0].reason, DropReason::MissingRef);
/// # Ok::<(), geocoordinates::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DropReason {
    /// An XMP property that does not read as its form: not a number, a rational or a
    /// time stamp. Also an `exif_version` that is not four digits, from either path.
    Unreadable,
    /// A rational with a zero denominator, such as the `0/0` some devices write for
    /// an unset tag.
    ZeroDenominator,
    /// A negative rational where the tag is a magnitude.
    Negative,
    /// A value that reads but is outside the tag's range: a bearing outside
    /// `[0, 360)`, a time of day past `23:59:59`, a time zone beyond `±23:59`, or a
    /// rational that overflows.
    OutOfRange,
    /// A Ref that names no known unit, north or surface.
    UnknownRef,
    /// A `GPSSpeed` with no `GPSSpeedRef`, so its unit is unknown. Left out under
    /// either [`AuxiliaryTagPolicy`].
    MissingRef,
}

/// An auxiliary tag left out of a [`CaptureGeo`], and why: the typed form of the
/// `fix.source.notes` entry written for it.
///
/// `#[non_exhaustive]`: only [`CaptureGeo::from_exif_with`] and
/// [`CaptureGeo::from_xmp_with`] build one, in [`CaptureGeo::dropped`].
///
/// ```
/// use geocoordinates::exif::{
///     AuxiliaryTag, AuxiliaryTagPolicy, CaptureGeo, DropReason, ExifGps, ExifOptions,
/// };
///
/// let mut gps = ExifGps::default();
/// let zero = (0_u32, 1_u32).into();
/// gps.latitude = Some([(10_u32, 1_u32).into(), zero, zero]);
/// gps.latitude_ref = Some("N".to_string());
/// gps.longitude = Some([(20_u32, 1_u32).into(), zero, zero]);
/// gps.longitude_ref = Some("E".to_string());
/// gps.altitude = Some((0_u32, 0_u32).into());
///
/// // The default policy fails on the `0/0` altitude; `Drop` reports it.
/// assert!(CaptureGeo::from_exif(&gps).is_err());
/// let lenient = ExifOptions::default().with_invalid_auxiliary(AuxiliaryTagPolicy::Drop);
/// let capture = CaptureGeo::from_exif_with(&gps, lenient)?;
/// let dropped = capture.dropped[0];
/// assert_eq!((dropped.tag, dropped.reason), (AuxiliaryTag::Altitude, DropReason::ZeroDenominator));
/// # Ok::<(), geocoordinates::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct DroppedTag {
    /// The value / Ref pair left out.
    pub tag: AuxiliaryTag,
    /// Why it was left out.
    pub reason: DropReason,
}

/// An auxiliary tag's error, with the [`DropReason`] it is reported under when
/// [`AuxiliaryTagPolicy::Drop`] drops it.
pub(super) struct Invalid {
    pub reason: DropReason,
    pub error: Error,
}

impl Invalid {
    pub(super) const fn new(reason: DropReason, error: Error) -> Self {
        Self { reason, error }
    }
}

/// The reason of an error no site classified: text that does not read is
/// [`DropReason::Unreadable`], a Ref field (`*_ref`) [`DropReason::UnknownRef`], and
/// any other value [`DropReason::OutOfRange`]. A zero denominator or a negative
/// rational is classified where it is found, by [`Invalid::new`].
impl From<Error> for Invalid {
    fn from(error: Error) -> Self {
        let reason = match &error {
            Error::Parse { .. } => DropReason::Unreadable,
            Error::InvalidValue { field, .. } if field.ends_with("_ref") => DropReason::UnknownRef,
            _ => DropReason::OutOfRange,
        };
        Self { reason, error }
    }
}

/// An auxiliary tag's value, absent, or the reason it is invalid.
pub(super) type TagValue<T> = std::result::Result<Option<T>, Invalid>;

/// Tag values with their numbers already read, from either path. An auxiliary tag
/// that failed to read keeps its error, for [`Tags::build`] to apply the
/// [`AuxiliaryTagPolicy`] to.
pub(super) struct Tags<'a> {
    pub raw: String,
    pub latitude: [f64; 3],
    pub latitude_ref: Option<&'a str>,
    pub longitude: [f64; 3],
    pub longitude_ref: Option<&'a str>,
    pub altitude: TagValue<f64>,
    pub altitude_ref: TagValue<u8>,
    pub exif_version: Option<&'a str>,
    pub map_datum: Option<&'a str>,
    pub h_positioning_error: TagValue<f64>,
    pub dop: TagValue<f64>,
    pub stamp: std::result::Result<Stamp, Invalid>,
    pub img_direction: TagValue<f64>,
    pub img_direction_ref: Option<&'a str>,
    pub speed: TagValue<f64>,
    pub speed_ref: Option<&'a str>,
    pub track: TagValue<f64>,
    pub track_ref: Option<&'a str>,
}

/// EXIF string padding removed: surrounding whitespace and NULs.
pub(super) fn clean(value: &str) -> &str {
    value.trim_matches(|c: char| c.is_whitespace() || c == '\0')
}

/// The tag's cleaned value, with a blank one read as absent.
pub(super) fn present(value: Option<&str>) -> Option<&str> {
    value.map(clean).filter(|v| !v.is_empty())
}

impl Tags<'_> {
    pub(super) fn build(self, options: ExifOptions) -> Result<CaptureGeo> {
        let lat = signed(self.latitude, self.latitude_ref, Axis::LATITUDE)?;
        let lon = signed(self.longitude, self.longitude_ref, Axis::LONGITUDE)?;

        let datum = present(self.map_datum);
        let crs = datum.and_then(crs_for_datum);
        let mut coord = Coordinate::new(lat, lon, crs.unwrap_or(Crs::Wgs84))?;
        if options.null_island == NullIslandPolicy::Reject && lat == 0.0 && lon == 0.0 {
            return Err(no_fix("position is exactly 0, 0"));
        }

        let confidence = if crs.is_some() {
            Confidence::CERTAIN
        } else {
            CONFIDENCE_DATUM_ASSUMED
        };
        let mut source = RawSource::new(self.raw, confidence);
        if crs.is_none() {
            source.notes.push(match datum {
                Some(name) => format!("GPSMapDatum {name:?} not recognised; assumed WGS-84"),
                None => "GPSMapDatum absent; assumed WGS-84".to_string(),
            });
            if !outside_china_box(lat, lon) {
                source.datum_ambiguity = Some(DatumAmbiguity::PossiblyGcj02);
            }
        }

        // Each value / Ref pair is read as one result, so either half failing drops
        // both under `AuxiliaryTagPolicy::Drop`.
        let mut auxiliary = Auxiliary {
            policy: options.invalid_auxiliary,
            notes: Vec::new(),
            dropped: Vec::new(),
        };
        let altitude_ref = self.altitude_ref;
        let exif_version = self.exif_version;
        let with_height = self.altitude.and_then(|meters| {
            Ok(height(meters, altitude_ref?, exif_version)?
                .map(|height| coord.with_height(height))
                .transpose()?)
        });
        if let Some(with_height) = auxiliary.keep(AuxiliaryTag::Altitude, with_height)? {
            coord = with_height;
        }
        let accuracy = self.h_positioning_error.and_then(|error| {
            Ok(error
                .map(|e| Accuracy::new(AccuracyKind::Bound, Some(Length::from_meters(e)), None))
                .transpose()?)
        });
        let accuracy = auxiliary.keep(AuxiliaryTag::HPositioningError, accuracy)?;
        let dop = auxiliary.keep(AuxiliaryTag::Dop, self.dop)?;
        let stamp = auxiliary.keep(AuxiliaryTag::TimeStamp, self.stamp.map(Some))?;
        let speed_ref = self.speed_ref;
        let speed = self.speed.and_then(|speed| {
            let factor = present(speed_ref).map(speed_factor).transpose()?;
            Ok(Some((speed, factor)))
        });
        let speed_mps = match auxiliary.keep(AuxiliaryTag::Speed, speed)? {
            Some((Some(speed), Some(factor))) => Some(speed * factor),
            Some((Some(_), None)) => {
                // Recorded here, at the tag's own position, so `dropped` and the
                // notes stay in tag order.
                auxiliary.record(
                    AuxiliaryTag::Speed,
                    DropReason::MissingRef,
                    "GPSSpeed has no GPSSpeedRef, so its unit is unknown; dropped".into(),
                );
                None
            }
            Some((None, _)) | None => None,
        };
        let img_direction_ref = self.img_direction_ref;
        let direction = self.img_direction.and_then(|degrees| {
            Ok(bearing(
                degrees,
                img_direction_ref,
                "img_direction",
                "img_direction_ref",
            )?)
        });
        let direction = auxiliary.keep(AuxiliaryTag::ImgDirection, direction)?;
        let track_ref = self.track_ref;
        let track = self
            .track
            .and_then(|degrees| Ok(bearing(degrees, track_ref, "track", "track_ref")?));
        let track = auxiliary.keep(AuxiliaryTag::Track, track)?;

        let (time, stamp_note) = stamp.map_or((None, None), |stamp| (stamp.time, stamp.note));
        source.notes.extend(stamp_note);
        source.notes.extend(auxiliary.notes);

        let mut fix = Fix::from_coord(coord);
        fix.accuracy = accuracy;
        fix.timestamp = time;
        fix.source = Some(source);

        Ok(CaptureGeo {
            fix,
            direction,
            speed_mps,
            track,
            dop,
            dropped: auxiliary.dropped,
        })
    }
}

/// The [`AuxiliaryTagPolicy`] in force, and a note and a [`DroppedTag`] for each tag
/// left out.
struct Auxiliary {
    policy: AuxiliaryTagPolicy,
    notes: Vec<String>,
    dropped: Vec<DroppedTag>,
}

impl Auxiliary {
    /// An auxiliary tag's value. An invalid one is its error under
    /// [`AuxiliaryTagPolicy::Reject`], and under [`AuxiliaryTagPolicy::Drop`] `None`,
    /// with a note naming the tag and a [`DroppedTag`] recording it.
    fn keep<T>(&mut self, tag: AuxiliaryTag, value: TagValue<T>) -> Result<Option<T>> {
        match (value, self.policy) {
            (Ok(value), _) => Ok(value),
            (Err(invalid), AuxiliaryTagPolicy::Reject) => Err(invalid.error),
            (Err(Invalid { reason, error }), AuxiliaryTagPolicy::Drop) => {
                let tags = tag.note_label();
                self.record(tag, reason, format!("{tags} invalid, dropped: {error}"));
                Ok(None)
            }
        }
    }

    /// Record `tag` as left out for `reason`, with `note` for a human.
    fn record(&mut self, tag: AuxiliaryTag, reason: DropReason, note: String) {
        self.notes.push(note);
        self.dropped.push(DroppedTag { tag, reason });
    }
}

/// The tag names and hemisphere letters of one axis.
struct Axis {
    field: &'static str,
    ref_field: &'static str,
    positive: &'static str,
    negative: &'static str,
}

impl Axis {
    const LATITUDE: Self = Self {
        field: "latitude",
        ref_field: "latitude_ref",
        positive: "N",
        negative: "S",
    };
    const LONGITUDE: Self = Self {
        field: "longitude",
        ref_field: "longitude_ref",
        positive: "E",
        negative: "W",
    };
}

/// Signed decimal degrees from degrees, minutes, seconds and a hemisphere letter.
fn signed(components: [f64; 3], reference: Option<&str>, axis: Axis) -> Result<f64> {
    let [degrees, minutes, seconds] = components;
    if minutes >= 60.0 || seconds >= 60.0 {
        return Err(Error::InvalidValue {
            field: axis.field,
            detail: format!("minutes and seconds must be under 60, got {minutes} and {seconds}"),
        });
    }
    let magnitude = degrees + minutes / 60.0 + seconds / 3600.0;
    let letter = reference.map_or("", clean);
    if letter.eq_ignore_ascii_case(axis.positive) {
        Ok(magnitude)
    } else if letter.eq_ignore_ascii_case(axis.negative) {
        Ok(-magnitude)
    } else {
        Err(Error::InvalidValue {
            field: axis.ref_field,
            detail: format!(
                "must be {} or {}, got {letter:?}",
                axis.positive, axis.negative
            ),
        })
    }
}

/// The CRS a `GPSMapDatum` value names, ignoring case and punctuation.
fn crs_for_datum(name: &str) -> Option<Crs> {
    let key: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    match key.as_str() {
        "WGS84" | "WGS1984" | "WORLDGEODETICSYSTEM1984" | "EPSG4326" => Some(Crs::Wgs84),
        "TOKYO" => Some(Crs::Tokyo),
        "GCJ02" => Some(Crs::Gcj02),
        "BD09" => Some(Crs::Bd09),
        _ => None,
    }
}

/// The height a `GPSAltitude` magnitude and `GPSAltitudeRef` describe in a file of
/// `version`; the Ref is checked with or without a magnitude, and the version only
/// where there is either to read. Subtracting from zero keeps a zero magnitude below
/// the surface from reading as `-0.0`.
fn height(meters: Option<f64>, reference: Option<u8>, version: Option<&str>) -> TagValue<Height> {
    if meters.is_none() && reference.is_none() {
        return Ok(None);
    }
    // Exif 3.0 (CIPA DC-008-2023, 4.6.7.1.6) moved 0 and 1 from sea level to the
    // ellipsoid, and gave sea level the codes 2 and 3, reserved until then.
    let exif_3 = is_exif_3(version)?;
    let surface: fn(f64) -> Height = match (reference.unwrap_or(0), exif_3) {
        (0, false) | (2, true) => Height::Orthometric,
        (1, false) | (3, true) => |m| Height::Orthometric(0.0 - m),
        (0, true) => Height::Ellipsoidal,
        (1, true) => |m| Height::Ellipsoidal(0.0 - m),
        (other, _) => {
            let allowed = if exif_3 {
                "0, 1, 2 or 3"
            } else {
                "0 or 1 unless exif_version is 0300 or later"
            };
            return Err(Invalid::from(Error::InvalidValue {
                field: "altitude_ref",
                detail: format!("must be {allowed}, got {other}"),
            }));
        }
    };
    Ok(meters.map(surface))
}

/// Whether an `ExifVersion` is 0300 or later; an absent or blank one is not. One that
/// is not four digits is an error, as guessing would silently pick a surface.
fn is_exif_3(version: Option<&str>) -> Result<bool, Invalid> {
    let Some(version) = present(version) else {
        return Ok(false);
    };
    fixed_digits(version, 4)
        .map(|number| number >= 300)
        .ok_or_else(|| {
            Invalid::new(
                DropReason::Unreadable,
                Error::InvalidValue {
                    field: "exif_version",
                    detail: format!("must be four digits, got {version:?}"),
                },
            )
        })
}

fn speed_factor(unit: &str) -> Result<f64> {
    match unit.to_ascii_uppercase().as_str() {
        "K" => Ok(KMH_TO_MPS),
        "M" => Ok(MPH_TO_MPS),
        "N" => Ok(KNOT_TO_MPS),
        _ => Err(Error::InvalidValue {
            field: "speed_ref",
            detail: format!("must be K, M or N, got {unit:?}"),
        }),
    }
}

fn bearing(
    degrees: Option<f64>,
    reference: Option<&str>,
    field: &'static str,
    ref_field: &'static str,
) -> Result<Option<NorthBearing>> {
    let reference = match present(reference).map(str::to_ascii_uppercase).as_deref() {
        None => None,
        Some("T") => Some(NorthReference::True),
        Some("M") => Some(NorthReference::Magnetic),
        Some(other) => {
            return Err(Error::InvalidValue {
                field: ref_field,
                detail: format!("must be T or M, got {other:?}"),
            });
        }
    };
    degrees
        .map(|degrees| NorthBearing::checked(degrees, reference, field))
        .transpose()
}

/// The UTC timestamp of a stamp, and a note when its date could not be read.
pub(super) struct Stamp {
    pub time: Option<SystemTime>,
    pub note: Option<String>,
}

impl Stamp {
    /// Combine a date with a time of day at `offset_minutes` ahead of UTC.
    ///
    /// An out-of-range time is an error; a missing half, or a date that does not
    /// read as a calendar date, is no timestamp.
    pub(super) fn new(
        date: Option<&str>,
        time: Option<[f64; 3]>,
        offset_minutes: i64,
    ) -> Result<Self> {
        if let Some([hours, minutes, seconds]) = time {
            if hours >= 24.0 || minutes >= 60.0 || seconds >= 60.0 {
                return Err(Error::InvalidValue {
                    field: "time_stamp",
                    detail: format!("not a time of day: {hours}:{minutes}:{seconds}"),
                });
            }
        }
        let Some(date) = present(date) else {
            return Ok(Self {
                time: None,
                note: None,
            });
        };
        let Some(days) = days_from_date(date) else {
            return Ok(Self {
                time: None,
                note: Some(format!("date {date:?} unreadable; no timestamp")),
            });
        };
        Ok(Self {
            time: time.and_then(|time| instant(days, time, offset_minutes)),
            note: None,
        })
    }
}

/// Days since the Unix epoch of a `YYYY:MM:DD` or `YYYY-MM-DD` date.
fn days_from_date(date: &str) -> Option<i64> {
    let mut parts = date.split([':', '-']);
    let year = fixed_digits(parts.next()?, 4)?;
    let month = fixed_digits(parts.next()?, 2)?;
    let day = fixed_digits(parts.next()?, 2)?;
    if parts.next().is_some() || !(1..=12).contains(&month) {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=month_days)
        .contains(&day)
        .then(|| days_from_civil(year, month, day))
}

fn fixed_digits(text: &str, width: usize) -> Option<i64> {
    (text.len() == width && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

/// The instant of a time of day on a day, taking the fraction apart from the whole
/// seconds so a fractional-seconds rational keeps its nanoseconds.
fn instant(
    days: i64,
    [hours, minutes, seconds]: [f64; 3],
    offset_minutes: i64,
) -> Option<SystemTime> {
    let hours_minutes = hours * 3600.0 + minutes * 60.0;
    let whole = hours_minutes.floor() + seconds.floor();
    let fraction = hours_minutes.fract() + seconds.fract();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "whole is below 90 000 and an integer"
    )]
    let total = days * 86_400 - offset_minutes * 60 + whole as i64;
    let at_second = if total >= 0 {
        SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(total.unsigned_abs()))?
    } else {
        SystemTime::UNIX_EPOCH.checked_sub(Duration::from_secs(total.unsigned_abs()))?
    };
    // Rounded to the microsecond, past which a rational's f64 fraction is noise.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "fraction is in [0, 2), so the product fits and is nonnegative"
    )]
    let micros = (fraction * 1e6).round() as u64;
    at_second.checked_add(Duration::from_micros(micros))
}
