//! A scene of an answer (ADR-0112) as a picture, for chat apps: its bodies where they end, and the
//! way each one went. The apps turn it around and play it (`packages/client/src/scene.ts`, which
//! looks at it the same way): metres, z up, quaternions written w, x, y, z.

use std::f64::consts::{PI, TAU};
use std::fmt::Write as _;

use serde_json::Value;

use crate::chart::{self, Picture};

type Vec3 = [f64; 3];

const WIDTH: f64 = 760.0;
const HEIGHT: f64 = 475.0;
/// The first look of the apps: around, above, and the height of the picture, in radians.
const AROUND: f64 = -0.9;
const ABOVE: f64 = 0.42;
const FIELD: f64 = 40.0 * PI / 180.0;
const LIGHT: Vec3 = [0.36, -0.48, 0.8];
const SIDES: u32 = 14;
const GROUND: &str = "#d9d6e6";

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn minus(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: Vec3) -> Vec3 {
    let long = dot(a, a).sqrt();
    if long > 0.0 { a.map(|n| n / long) } else { a }
}

fn numbers(value: &Value) -> Vec<f64> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_f64)
        .collect()
}

/// `v` turned by the quaternion `q`.
fn turned(q: [f64; 4], v: Vec3) -> Vec3 {
    let axis = [q[1], q[2], q[3]];
    let t = cross(axis, v).map(|n| 2.0 * n);
    let side = cross(axis, t);
    [0, 1, 2].map(|k| v[k] + q[0] * t[k] + side[k])
}

struct Body {
    shape: String,
    size: Vec3,
    path: Vec<Vec3>,
    turn: [f64; 4],
    color: String,
}

impl Body {
    fn read(data: &Value, i: usize) -> Self {
        let shape = data["shape"].as_str().unwrap_or_default().to_owned();
        let size = numbers(&data["size"]);
        let first = size.first().copied().unwrap_or(1.0);
        let place = |v: &[f64]| (v.len() >= 3).then(|| [v[0], v[1], v[2]]);
        let steps: Vec<Vec<f64>> = data["path"]
            .as_array()
            .into_iter()
            .flatten()
            .map(numbers)
            .collect();
        let mut path: Vec<Vec3> = steps.iter().filter_map(|s| place(s)).collect();
        if path.is_empty() {
            path.push(place(&numbers(&data["at"])).unwrap_or_default());
        }
        let own = numbers(&data["turn"]);
        let last = steps.last().filter(|s| s.len() == 7).map(|s| s[3..].to_vec());
        let q = last.unwrap_or(own);
        let long = q.iter().map(|n| n * n).sum::<f64>().sqrt();
        let turn = if q.len() == 4 && long > 0.0 {
            [q[0] / long, q[1] / long, q[2] / long, q[3] / long]
        } else {
            [1.0, 0.0, 0.0, 0.0]
        };
        let color = data["color"].as_str().unwrap_or(if shape == "plane" {
            GROUND
        } else {
            chart::colour(i)
        });
        Self {
            size: [0, 1, 2].map(|k| size.get(k).copied().unwrap_or(first)),
            path,
            turn,
            color: color.to_owned(),
            shape,
        }
    }

    /// From its centre to its farthest point.
    fn reach(&self) -> f64 {
        let [a, b, c] = self.size;
        match self.shape.as_str() {
            "sphere" => a,
            "box" => (a * a + b * b + c * c).sqrt() / 2.0,
            "plane" => a.hypot(b) / 2.0,
            "capsule" => a + b / 2.0,
            _ => a.hypot(b / 2.0),
        }
    }

    /// Its faces around its own centre, turning left seen from outside.
    fn faces(&self) -> Vec<Vec<Vec3>> {
        let [a, b, c] = self.size;
        match self.shape.as_str() {
            "plane" => {
                let (x, y) = (a / 2.0, b / 2.0);
                vec![vec![[-x, -y, 0.0], [x, -y, 0.0], [x, y, 0.0], [-x, y, 0.0]]]
            }
            "box" => {
                let ring = |z: f64| {
                    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                        .map(|(x, y)| [x * a / 2.0, y * b / 2.0, z * c / 2.0])
                        .to_vec()
                };
                closed(&[ring(-1.0), ring(1.0)])
            }
            "cone" => lathe(&[(a, -b / 2.0), (a * 1e-3, b / 2.0)]),
            "cylinder" => lathe(&[(a, -b / 2.0), (a, b / 2.0)]),
            shape => {
                // A ball, or a capsule: a ball whose halves are apart.
                let apart = if shape == "capsule" { b / 2.0 } else { 0.0 };
                let under = [-85.0, -60.0, -30.0, 0.0].map(|d| (d, -apart));
                let over = [0.0, 30.0, 60.0, 85.0].map(|d| (d, apart));
                let rings: Vec<(f64, f64)> = under
                    .into_iter()
                    .chain(over.into_iter().skip(usize::from(apart == 0.0)))
                    .map(|(deg, z): (f64, f64)| (a * deg.to_radians().cos(), a * deg.to_radians().sin() + z))
                    .collect();
                lathe(&rings)
            }
        }
    }
}

/// Rings of points, one above the other, closed at both ends.
fn closed(rings: &[Vec<Vec3>]) -> Vec<Vec<Vec3>> {
    let mut faces = Vec::new();
    if let (Some(first), Some(last)) = (rings.first(), rings.last()) {
        faces.push(first.iter().rev().copied().collect());
        faces.push(last.clone());
    }
    for pair in rings.windows(2) {
        let count = pair[0].len();
        for i in 0..count {
            let next = (i + 1) % count;
            faces.push(vec![pair[0][i], pair[0][next], pair[1][next], pair[1][i]]);
        }
    }
    faces
}

fn lathe(rings: &[(f64, f64)]) -> Vec<Vec<Vec3>> {
    let ring = |&(r, z): &(f64, f64)| {
        (0..SIDES)
            .map(|i| f64::from(i) / f64::from(SIDES) * TAU)
            .map(|angle| [r * angle.cos(), r * angle.sin(), z])
            .collect()
    };
    closed(&rings.iter().map(ring).collect::<Vec<_>>())
}

/// `#rrggbb` as this much of its light.
fn shaded(color: &str, light: f64) -> String {
    let part = |i: usize| {
        let whole = color.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok());
        (f64::from(whole.unwrap_or(128)) * light).round()
    };
    format!("rgb({},{},{})", part(1), part(3), part(5))
}

/// What can be seen of a scene whose bodies are in the answer; `None` when there are none.
pub(crate) fn draw(data: &Value) -> Option<Picture> {
    let bodies: Vec<Body> = data["bodies"]
        .as_array()?
        .iter()
        .enumerate()
        .map(|(i, b)| Body::read(b, i))
        .collect();
    // The ground does not count beside others.
    let alone = bodies.iter().all(|b| b.shape == "plane");
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for body in bodies.iter().filter(|b| alone || b.shape != "plane") {
        let far = body.reach();
        for at in &body.path {
            for k in 0..3 {
                low[k] = low[k].min(at[k] - far);
                high[k] = high[k].max(at[k] + far);
            }
        }
    }
    let center = [0, 1, 2].map(|k| f64::midpoint(low[k], high[k]));
    let across = minus(high, low);
    let radius = (dot(across, across).sqrt() / 2.0).max(1e-6);
    if !radius.is_finite() {
        return None;
    }
    let far = radius / (FIELD / 2.0).sin() * 1.05;
    let eye = [
        center[0] + far * ABOVE.cos() * AROUND.cos(),
        center[1] + far * ABOVE.cos() * AROUND.sin(),
        center[2] + far * ABOVE.sin(),
    ];
    let ahead = norm(minus(center, eye));
    let right = norm(cross(ahead, [0.0, 0.0, 1.0]));
    let up = cross(right, ahead);
    let scale = HEIGHT / 2.0 / (FIELD / 2.0).tan();
    let near = radius * 1e-3;
    // Where a point is in the picture, and how deep.
    let seen = |p: Vec3| {
        let from = minus(p, eye);
        let deep = dot(from, ahead);
        (deep > near).then(|| {
            let at = scale / deep;
            let (x, y) = (dot(from, right) * at, dot(from, up) * at);
            (WIDTH / 2.0 + x, HEIGHT / 2.0 - y, deep)
        })
    };

    let mut ground = String::new();
    let mut drawn: Vec<(f64, String)> = Vec::new();
    let mut ways = String::new();
    for body in &bodies {
        let last = body.path.last().copied().unwrap_or_default();
        let flat = body.shape == "plane";
        for face in body.faces() {
            let placed: Vec<Vec3> = face
                .iter()
                .map(|p| turned(body.turn, *p))
                .map(|p| [0, 1, 2].map(|k| p[k] + last[k]))
                .collect();
            let out = norm(cross(minus(placed[1], placed[0]), minus(placed[2], placed[0])));
            let facing = dot(out, minus(eye, placed[0]));
            if !flat && facing <= 0.0 {
                continue;
            }
            let Some(corners) = placed.iter().map(|p| seen(*p)).collect::<Option<Vec<_>>>() else {
                continue;
            };
            let lit = dot(out, LIGHT) * if facing < 0.0 { -1.0 } else { 1.0 };
            let fill = shaded(&body.color, 0.62 + 0.38 * lit.max(0.0));
            let points: Vec<String> = corners.iter().map(|(x, y, _)| format!("{x:.1},{y:.1}")).collect();
            let polygon = format!(
                r#"<polygon points="{}" fill="{fill}" stroke="{fill}" stroke-width="0.6"/>"#,
                points.join(" ")
            );
            if flat {
                ground.push_str(&polygon);
            } else {
                let deep = corners.iter().map(|c| c.2).fold(0.0, f64::max);
                drawn.push((deep, polygon));
            }
        }
        if body.path.len() > 1 {
            let points: Vec<String> = body
                .path
                .iter()
                .filter_map(|p| seen(*p))
                .map(|(x, y, _)| format!("{x:.1},{y:.1}"))
                .collect();
            let _ = write!(
                ways,
                r#"<polyline points="{}" fill="none" stroke="{}" stroke-width="2" stroke-dasharray="5 5" opacity="0.7"/>"#,
                points.join(" "),
                body.color
            );
        }
    }
    drawn.sort_by(|a, b| b.0.total_cmp(&a.0));
    let solids: String = drawn.into_iter().map(|(_, polygon)| polygon).collect();
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}"><rect width="100%" height="100%" fill="white"/>{ground}{ways}{solids}</svg>"#
    );
    Some(Picture {
        png: chart::png(&svg)?,
        title: data["title"].as_str().unwrap_or_default().trim().to_owned(),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    #[test]
    fn every_shape_is_drawn_and_a_file_is_not() {
        let bodies: Vec<Value> = ["box", "sphere", "cylinder", "capsule", "cone", "plane"]
            .iter()
            .enumerate()
            .map(|(i, shape)| json!({"shape": shape, "size": [1, 1, 1], "at": [i * 2, 0, 0]}))
            .collect();
        let picture = draw(&json!({"title": "Shapes", "bodies": bodies})).unwrap();
        assert!(picture.png.starts_with(b"\x89PNG"));
        assert_eq!(picture.title, "Shapes");
        assert!(draw(&json!({"file": "0190b5a0-0000-7000-8000-000000000001"})).is_none());
    }

    #[test]
    fn a_body_is_shown_where_its_way_ends() {
        let turn = std::f64::consts::FRAC_1_SQRT_2;
        let body = Body::read(
            &json!({"shape": "box", "size": [2], "path": [[0, 0, 0], [1, 2, 3, turn, 0, 0, turn]]}),
            0,
        );
        assert_eq!((body.path.len(), body.size), (2, [2.0; 3]));
        let there = turned(body.turn, [1.0, 0.0, 0.0]);
        assert!((there[1] - 1.0).abs() < 1e-9, "{there:?}");
    }

    #[test]
    fn faces_are_turned_outwards() {
        for shape in ["box", "sphere", "cylinder", "capsule", "cone"] {
            let body = Body::read(&json!({"shape": shape, "size": [1, 2, 3]}), 0);
            for face in body.faces() {
                let out = cross(minus(face[1], face[0]), minus(face[2], face[0]));
                let middle = face.iter().fold([0.0; 3], |m, p| [0, 1, 2].map(|k| m[k] + p[k]));
                assert!(dot(out, middle) > 0.0, "{shape}: {face:?}");
            }
        }
    }
}
