# geocoordinates-geonames

The GeoNames `cities1000` gazetteer that
[`geocoordinates`](https://crates.io/crates/geocoordinates)' `reverse-bundled`
feature compiles in: 171,703 populated places and administrative seats from the
GeoNames dump of 2026-11-03, without alternate names, in the `geocoordinates`
gazetteer format (6.0 MB, 3.6 MB gzip-compressed).

Do not depend on this crate directly to reverse-geocode: enable `reverse-bundled`
on `geocoordinates` and call `Gazetteer::bundled`. The crate exposes the bytes
(`CITIES1000`) and the credit line they need (`ATTRIBUTION`).

## Licence and attribution

This crate is data derived from [GeoNames](https://www.geonames.org/), licensed
under [Creative Commons Attribution 4.0 International](https://creativecommons.org/licenses/by/4.0/)
(CC BY 4.0, SPDX `CC-BY-4.0`); the licence text is in [`LICENSE`](LICENSE). It is
kept out of `geocoordinates` so that crate stays `MIT OR Apache-2.0` for every
consumer that does not enable `reverse-bundled`.

An application that shows places from this data must credit GeoNames. The credit
line, stored in the file and returned by `Gazetteer::attribution`, is:

> Contains data from GeoNames (https://www.geonames.org/), licensed under CC BY
> 4.0 (https://creativecommons.org/licenses/by/4.0/). Filtered and converted to
> the geocoordinates gazetteer format.

The change made: GeoNames' `cities1000.txt`, `admin1CodesASCII.txt` and
`admin2Codes.txt` were filtered to populated places that still exist and converted
to the gazetteer format by `geocoordinates-gazetteer`.

## Regenerating

From the repository root, with `cities1000.txt` (unzipped from `cities1000.zip`),
`admin1CodesASCII.txt` and `admin2Codes.txt` from the
[GeoNames dump](https://download.geonames.org/export/dump/), and the dump's date
as `--source-date`:

```bash
cargo run -p geocoordinates-gazetteer -- --cities cities1000.txt \
    --admin1 admin1CodesASCII.txt --admin2 admin2Codes.txt \
    --source-date YYYY-MM-DD --out crates/geocoordinates-geonames/data/geonames-cities1000.gaz
(cd crates/geocoordinates-geonames && sha256sum data/geonames-cities1000.gaz > data/geonames-cities1000.gaz.sha256)
```

GeoNames publishes only its current dump, so a file cannot be rebuilt from an
earlier date: the pinned SHA-256 is what `mise run geonames-check` (and CI) holds
the committed file to. Update the date, the counts and the sizes above, in
`src/lib.rs`, and in the core crate's docs with the file.
