// Java access to the EXIF, privacy and error records with
// unsigned fields (see Unsigned.kt).
package io.github.justin13888.geocoordinates

import uniffi.geocoordinates_ffi.ExifGps
import uniffi.geocoordinates_ffi.ExifRational
import uniffi.geocoordinates_ffi.GeoException
import uniffi.geocoordinates_ffi.Precision
import uniffi.geocoordinates_ffi.SnapGrid

/** Java access to [ExifGps] and [ExifRational.Unsigned], whose fields are unsigned. */
object Exif {
    /** An [ExifGps] with every tag unset; set each tag through its setter. */
    @JvmStatic
    fun exifGps(): ExifGps = ExifGps()

    /** [ExifGps.altitudeRef], or null where unset. */
    @JvmStatic
    fun exifGpsAltitudeRef(gps: ExifGps): Int? = gps.altitudeRef?.toInt()

    /** Sets [ExifGps.altitudeRef], in `[0, 255]`; null to unset it. */
    @JvmStatic
    fun setExifGpsAltitudeRef(gps: ExifGps, altitudeRef: Int?) {
        gps.altitudeRef = toOptionalUByteArg(altitudeRef, "altitudeRef")
    }

    /** An EXIF `RATIONAL`, each part in `[0, 2^32)`. */
    @JvmStatic
    fun unsignedRational(numerator: Long, denominator: Long): ExifRational.Unsigned =
        ExifRational.Unsigned(toUIntArg(numerator, "numerator"), toUIntArg(denominator, "denominator"))

    /** [ExifRational.Unsigned.numerator]. */
    @JvmStatic
    fun unsignedRationalNumerator(rational: ExifRational.Unsigned): Long = rational.numerator.toLong()

    /** [ExifRational.Unsigned.denominator]. */
    @JvmStatic
    fun unsignedRationalDenominator(rational: ExifRational.Unsigned): Long = rational.denominator.toLong()
}

/** Java access to [Precision], whose level is unsigned. */
object Privacy {
    /** A [Precision] record (unchecked, like the record; see `precisionValidate`). */
    @JvmStatic
    fun precision(grid: SnapGrid, level: Int): Precision = Precision(grid, toUByteArg(level, "level"))

    /** [Precision.level]. */
    @JvmStatic
    fun precisionLevel(precision: Precision): Int = precision.level.toInt()
}

/** Java access to [GeoException.InvalidCellId], whose offending id is `u64`. */
object GeoErrors {
    /** A [GeoException.InvalidCellId], for Java code or a test to build. */
    @JvmStatic
    fun invalidCellId(grid: String, value: Long): GeoException.InvalidCellId =
        GeoException.InvalidCellId(grid, value.toULong())

    /** [GeoException.InvalidCellId.value]: the offending id's 64 bits. */
    @JvmStatic
    fun invalidCellIdValue(error: GeoException.InvalidCellId): Long = error.value.toLong()
}
