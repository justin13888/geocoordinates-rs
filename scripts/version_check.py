"""Fail when a crate or binding manifest's version is not the workspace version.

Every artifact of a release ships the workspace version in Cargo.toml
(`[workspace.package] version`). The core, FFI and GeoNames data crates inherit
it, maturin reads it for the Python wheel, and the JVM build reads it from
Cargo.toml, so none may hold a second copy; this fails if one does. The core
crate's registry requirement on the data crate must name it exactly. The npm
manifest must hold a literal version, a copy `mise run version-sync` writes and
this holds to the workspace version.

Run from the repository root, through `mise run version-check`.
"""

import json
import pathlib
import re
import sys
import tomllib


def read(path):
    return pathlib.Path(path).read_text(encoding="utf-8")


def main():
    root = tomllib.loads(read("Cargo.toml"))
    version = root.get("workspace", {}).get("package", {}).get("version")
    if not isinstance(version, str):
        sys.exit("version-check: Cargo.toml has no [workspace.package] version")

    errors = []
    for path in (
        "Cargo.toml",
        "crates/geocoordinates-ffi/Cargo.toml",
        "crates/geocoordinates-geonames/Cargo.toml",
    ):
        if tomllib.loads(read(path))["package"].get("version") != {"workspace": True}:
            errors.append(f"{path}: [package] must say `version.workspace = true`")

    # `cargo publish` keeps only the registry half of this path dependency.
    geonames = root.get("dependencies", {}).get("geocoordinates-geonames", {})
    if geonames.get("version") != version:
        errors.append(
            f"Cargo.toml: geocoordinates-geonames requires {geonames.get('version')!r}, "
            f"not the workspace version {version!r}"
        )

    web = "crates/geocoordinates-ffi/web"
    manifest = json.loads(read(f"{web}/package.json"))
    lock = json.loads(read(f"{web}/package-lock.json"))
    for where, found in (
        (f"{web}/package.json", manifest.get("version")),
        (f"{web}/package-lock.json", lock.get("version")),
        (
            f'{web}/package-lock.json packages[""]',
            lock.get("packages", {}).get("", {}).get("version"),
        ),
    ):
        if found != version:
            errors.append(f"{where}: version {found!r}, not the workspace version {version!r}")

    project = tomllib.loads(read("crates/geocoordinates-ffi/pyproject.toml"))["project"]
    if "version" in project or "version" not in project.get("dynamic", []):
        errors.append(
            "crates/geocoordinates-ffi/pyproject.toml: version must be dynamic "
            "(maturin reads the FFI crate's)"
        )

    gradle = "crates/geocoordinates-ffi/jvm/build.gradle.kts"
    if re.search(r'^\s*(?:project\.)?version\s*=.*"[0-9]', read(gradle), re.MULTILINE):
        errors.append(f"{gradle}: the project version holds a literal; read it from Cargo.toml")

    if errors:
        print("\n".join(errors), file=sys.stderr)
        print("version-check: run `mise run version-sync` for the npm manifest", file=sys.stderr)
        sys.exit(1)
    print(f"version-check: every manifest ships {version}")


if __name__ == "__main__":
    main()
