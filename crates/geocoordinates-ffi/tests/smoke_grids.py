"""Chosen-zone UTM and grid cell extents, part of the Python smoke test.

Not run on its own: `smoke.py` executes it with its own globals (`gc`, `approx`,
`wgs84_coord`), so it shares that file's bindings import and setup.
"""

x = gc.extended_utm_from_coordinate(wgs84_coord(48.0, 15.0), 32)  # zone 33, on zone 32's grid
assert x.zone == 32 and approx(x.easting_m, 947_487.189_8, 1e-3), x
gc.extended_utm_validate(x)
assert approx(gc.extended_utm_to_coordinate(x).lon, 15.0, 1e-9)

corner = gc.mgrs_south_west("18TWL8307")
assert approx(gc.utm_from_coordinate(corner).easting_m, 583_000.0, 1e-6), corner

cell = gc.geohash_bounds("ezs42")
assert (cell.south, cell.west) == (42.5830078125, -5.625), cell
cell = gc.plus_code_bounds("8FVC2222+22")
assert (cell.south, cell.west, cell.north, cell.east) == (47.0, 8.0, 47.000125, 8.000125), cell

zurich = wgs84_coord(47.4, 8.6)
assert gc.plus_code_shorten("8FVC9G8F+6W", zurich) == "9G8F+6W"
assert gc.plus_code_shorten("8FVC0000+", zurich) is None
assert gc.short_plus_code_recover_nearest("9G8F+6W", zurich) == "8FVC9G8F+6W"
assert gc.short_plus_code_canonicalize(" 9g8f+6w") == "9G8F+6W"
