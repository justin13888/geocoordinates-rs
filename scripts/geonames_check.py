"""Fail when the bundled GeoNames gazetteer is not the bytes that were generated.

`crates/geocoordinates-geonames/data/geonames-cities1000.gaz` is what
`geocoordinates-gazetteer` wrote from a GeoNames dump. GeoNames publishes only
its current dump, so the file cannot be rebuilt from its source date and
compared; instead its SHA-256, written beside it when it was generated
(`data/geonames-cities1000.gaz.sha256`, in `sha256sum`'s format), pins the
bytes. The regeneration command is in that crate's README.

Run from the repository root, through `mise run geonames-check`.
"""

import hashlib
import pathlib
import sys

CRATE = pathlib.Path("crates/geocoordinates-geonames")
NAME = "data/geonames-cities1000.gaz"


def main():
    data, pin = CRATE / NAME, CRATE / f"{NAME}.sha256"
    # `sha256sum` writes `<digest>  <path>`, or `<digest> *<path>` in binary mode.
    fields = pin.read_text(encoding="utf-8").split() if pin.is_file() else []
    if len(fields) != 2 or len(fields[0]) != 64 or fields[1].lstrip("*") != NAME:
        sys.exit(f"geonames-check: {pin} must hold one `<sha256>  {NAME}` line")
    if not data.is_file():
        sys.exit(f"geonames-check: {data} is missing")
    actual = hashlib.sha256(data.read_bytes()).hexdigest()
    if actual != fields[0].lower():
        sys.exit(f"geonames-check: {data} has SHA-256 {actual}, not the pinned {fields[0]}")
    print(f"geonames-check: {data} matches its pinned SHA-256")


if __name__ == "__main__":
    main()
