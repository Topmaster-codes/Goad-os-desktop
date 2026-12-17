#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Draws earth.svg, the vector map of the `earth` live wallpaper. Standard library only.

    npm pack world-atlas@2.0.2 all-the-cities@3.1.0   # then unpack both
    python3 build-earth.py world-atlas/land-50m.json all-the-cities/cities.pbf > earth.svg

The coastlines are Natural Earth's 1:50m land (public domain). The cities, which light up the
night side, are GeoNames places (CC BY 4.0, https://www.geonames.org).

The map is equirectangular: x = longitude + 180, y = 90 - latitude. goad-wall reads it with
svg.rs, so paths use only M, L and Z.
"""

import json
import math
import sys

MIN_PEOPLE = 100_000


def land_rings(path):
    """One list of rings per polygon: the outline first, then its lakes."""
    with open(path, encoding="utf-8") as file:
        topology = json.load(file)
    scale = topology["transform"]["scale"]
    shift = topology["transform"]["translate"]
    arcs = []
    for arc in topology["arcs"]:
        x = y = 0
        points = []
        for dx, dy in arc:
            x, y = x + dx, y + dy
            points.append((x * scale[0] + shift[0], y * scale[1] + shift[1]))
        arcs.append(points)

    def ring(indices):
        points = []
        for index in indices:
            arc = arcs[index] if index >= 0 else arcs[~index][::-1]
            points.extend(arc[1:] if points else arc)
        return points

    def polygons(shape):
        if shape["type"] == "GeometryCollection":
            for part in shape["geometries"]:
                yield from polygons(part)
        elif shape["type"] == "Polygon":
            yield [ring(r) for r in shape["arcs"]]
        elif shape["type"] == "MultiPolygon":
            for polygon in shape["arcs"]:
                yield [ring(r) for r in polygon]

    yield from polygons(topology["objects"]["land"])


def cities(path):
    """(longitude, latitude, population) out of all-the-cities' protobuf file."""
    with open(path, "rb") as file:
        data = file.read()
    at = 0

    def varint():
        nonlocal at
        value = shift = 0
        while True:
            byte = data[at]
            at += 1
            value |= (byte & 0x7F) << shift
            shift += 7
            if byte < 0x80:
                return value

    def signed():
        value = varint()
        return (value >> 1) ^ -(value & 1)

    lon = lat = 0
    while at < len(data):
        end = varint() + at
        people = 0
        while at < end:
            key = varint()
            field, wire = key >> 3, key & 7
            if field == 10:
                lon += signed()
            elif field == 11:
                lat += signed()
            elif field == 9:
                people = varint()
            elif wire == 2:
                length = varint()
                at += length
            else:
                varint()
        yield lon / 1e5, lat / 1e5, people


def place(lon, lat):
    return f"{lon + 180:.2f} {90 - lat:.2f}"


def unwrapped(ring):
    """A ring that crosses the date line carries on past it instead of jumping back over the map.
    The edge along the south pole really does run the whole way round, so it is left alone."""
    out = [ring[0]]
    turns = 0.0
    for (before, was), (lon, lat) in zip(ring, ring[1:]):
        if not (was <= -89.9 and lat <= -89.9):
            if lon - before > 180:
                turns -= 360
            elif lon - before < -180:
                turns += 360
        out.append((lon + turns, lat))
    # most of the ring belongs on the map, wherever it happened to start
    middle = sorted(lon for lon, _ in out)[len(out) // 2]
    home = 360 * round(middle / 360)
    return [(lon - home, lat) for lon, lat in out]


def on_pole(ring):
    return all(lat <= -89.9 for _, lat in ring)


def outline(ring):
    points = unwrapped(ring)
    # A coast that goes right round the world (Antarctica's) is closed by way of the pole.
    if abs(points[-1][0] - points[0][0]) > 180:
        points += [(points[-1][0], -90.0), (points[0][0], -90.0), points[0]]
    words = []
    last = None
    # the closing point is the Z
    for lon, lat in points[:-1]:
        word = place(lon, lat)
        if word != last:
            words.append(word)
            last = word
    if len(words) < 3:
        return ""
    return "M" + "L".join(words) + "Z"


def main():
    land, towns = sys.argv[1], sys.argv[2]
    out = [
        '<?xml version="1.0" encoding="UTF-8"?>',
        "<!-- Built by build-earth.py. Coastlines: Natural Earth (public domain).",
        "     Cities: GeoNames, https://www.geonames.org (CC BY 4.0). -->",
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 360 180" width="3600" height="1800">',
        '<rect width="360" height="180" fill="#071b22"/>',
        '<g fill="#164c58" stroke="#62b7c9" stroke-width="0.12" fill-rule="evenodd">',
    ]
    for rings in land_rings(land):
        # the source also draws a ring round the pole itself, which would cut a hole there
        d = "".join(outline(ring) for ring in rings if not on_pole(ring))
        if d:
            out.append(f'<path d="{d}"/>')
    out.append("</g>")
    out.append('<g fill="#eff9fb">')
    for lon, lat, people in cities(towns):
        if people >= MIN_PEOPLE:
            # a little dot for a town, a bigger one for a great city
            radius = 0.10 + 0.11 * min(math.log10(people / MIN_PEOPLE), 2.3)
            out.append(
                f'<circle cx="{lon + 180:.2f}" cy="{90 - lat:.2f}" r="{radius:.2f}"/>'
            )
    out.append("</g>")
    out.append("</svg>")
    print("\n".join(out))


if __name__ == "__main__":
    main()
