//! The `earth` wallpaper's geometry, read from the vector map `assets/earth.svg`: the land as
//! triangles small enough to bend round a sphere, the coastlines as line segments and the great
//! cities as points. Everything is a longitude and latitude in degrees; the shader puts it on the
//! globe, so it stays sharp at any resolution.

use earcut::Earcut;

use crate::design::Instance;
use crate::svg;

const MAP: &str = include_str!("../assets/earth.svg");

/// The longest edge a land triangle keeps, in degrees. A flat edge of this length sags less than
/// a pixel below the sphere, even on an 8K screen.
const LONGEST: f32 = 4.0;

/// What kind of point or line an instance is, in `b[2]`.
pub const COAST: f32 = 0.0;
pub const CITY: f32 = 1.0;

pub struct Globe {
    /// Three corners per triangle: longitude, latitude, and two spare numbers.
    pub land: Vec<[f32; 4]>,
    pub instances: Vec<Instance>,
}

// the map is equirectangular: x = longitude + 180, y = 90 - latitude
fn to_degrees(point: [f32; 2]) -> [f32; 2] {
    [point[0] - 180.0, 90.0 - point[1]]
}

// an edge along the date line or the south pole is where the flat map was cut, not a coast
fn is_cut(a: [f32; 2], b: [f32; 2]) -> bool {
    let date_line = |p: [f32; 2]| ((p[0].rem_euclid(360.0)) - 180.0).abs() < 0.02;
    let pole = |p: [f32; 2]| p[1] <= -89.9;
    (date_line(a) && date_line(b)) || (pole(a) && pole(b))
}

fn longest_edge(corners: &[[f32; 2]; 3]) -> (usize, f32) {
    let mut longest = (0, 0.0);
    for i in 0..3 {
        let (a, b) = (corners[i], corners[(i + 1) % 3]);
        let length = (a[0] - b[0]).hypot(a[1] - b[1]);
        if length > longest.1 {
            longest = (i, length);
        }
    }
    longest
}

// Halves the longest edge until none is too long. Both triangles beside an edge halve it at the
// same point, so no gaps open between them.
fn subdivide(corners: [[f32; 2]; 3], out: &mut Vec<[f32; 4]>) {
    let mut stack = vec![corners];
    while let Some(t) = stack.pop() {
        let (edge, length) = longest_edge(&t);
        if length <= LONGEST {
            out.extend(t.map(|p| [p[0], p[1], 0.0, 0.0]));
            continue;
        }
        let (a, b, c) = (t[edge], t[(edge + 1) % 3], t[(edge + 2) % 3]);
        let middle = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        stack.push([a, middle, c]);
        stack.push([middle, b, c]);
    }
}

impl Globe {
    pub fn load() -> Self {
        Self::parse(MAP)
    }

    fn parse(map: &str) -> Self {
        let mut land = Vec::new();
        let mut instances = Vec::new();
        let mut cutter = Earcut::<f32>::new();
        let mut triangles: Vec<u32> = Vec::new();

        for tag in svg::tags(map) {
            if tag.name == "path" {
                let Some(d) = tag.get("d") else { continue };
                // the outline of a piece of land, then its lakes
                let mut points: Vec<[f32; 2]> = Vec::new();
                let mut holes: Vec<u32> = Vec::new();
                for mut ring in svg::subpaths(d) {
                    for point in &mut ring {
                        *point = to_degrees(*point);
                    }
                    for edge in ring.windows(2) {
                        let (a, b) = (edge[0], edge[1]);
                        if !is_cut(a, b) {
                            instances.push(Instance {
                                a: [a[0], a[1], b[0], b[1]],
                                b: [0.0, 0.0, COAST, 1.1],
                                c: [a[0], a[1], 0.8, 0.0],
                            });
                        }
                    }
                    // Z repeated the first point, which the triangulation does not want
                    ring.pop();
                    if ring.len() < 3 {
                        continue;
                    }
                    if !points.is_empty() {
                        holes.push(points.len() as u32);
                    }
                    points.append(&mut ring);
                }
                cutter.earcut(points.iter().copied(), &holes, &mut triangles);
                for t in triangles.as_chunks::<3>().0 {
                    subdivide(t.map(|i| points[i as usize]), &mut land);
                }
            } else if tag.name == "circle" {
                let (Some(x), Some(y), Some(r)) = (tag.num("cx"), tag.num("cy"), tag.num("r"))
                else {
                    continue;
                };
                let at = to_degrees([x, y]);
                instances.push(Instance {
                    a: [at[0], at[1], at[0], at[1]],
                    // the map's radius, made a little larger so a city still shows from space
                    b: [0.0, 0.0, CITY, 1.0 + r * 9.0],
                    c: [at[0], at[1], 0.9, 0.0],
                });
            }
        }
        Self { land, instances }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_has_its_land_coasts_and_cities() {
        let globe = Globe::load();
        assert_eq!(globe.land.len() % 3, 0);
        assert!(globe.land.len() > 100_000, "{}", globe.land.len());
        let cities = globe.instances.iter().filter(|i| i.b[2] == CITY).count();
        let coasts = globe.instances.len() - cities;
        assert!(cities > 4000, "{cities}");
        assert!(coasts > 50_000, "{coasts}");
    }

    #[test]
    fn no_land_triangle_is_too_long_to_bend() {
        let globe = Globe::load();
        for t in globe.land.as_chunks::<3>().0 {
            let corners = t.map(|v| [v[0], v[1]]);
            assert!(longest_edge(&corners).1 <= LONGEST + 0.001);
        }
    }

    #[test]
    fn the_cuts_of_the_flat_map_are_not_coasts() {
        assert!(is_cut([180.0, 10.0], [180.0, 11.0]));
        assert!(is_cut([-180.0, 10.0], [180.0, 11.0]));
        assert!(is_cut([-20.0, -90.0], [40.0, -90.0]));
        assert!(!is_cut([179.0, 10.0], [180.0, 11.0]));
    }

    #[test]
    fn halving_keeps_the_area() {
        let area = |t: &[[f32; 4]]| {
            t.as_chunks::<3>()
                .0
                .iter()
                .map(|[a, b, c]| {
                    ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
                })
                .sum::<f32>()
        };
        let mut out = Vec::new();
        subdivide([[0.0, 0.0], [20.0, 0.0], [0.0, 10.0]], &mut out);
        assert!((area(&out) - 100.0).abs() < 0.01);
    }
}
