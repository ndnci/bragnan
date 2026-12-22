//! A chart as a picture, for chat apps: the same numbers, colours and kinds as in the apps, on white.
//! Drawn as SVG by us and made a PNG with fonts of our own (`fonts/`): what is on the server never
//! changes a picture. A chart whose words need letters we have no font for (Chinese, Japanese,
//! Korean) is a table instead.

use std::fmt::Write as _;
use std::sync::LazyLock;

use resvg::{tiny_skia, usvg};
use serde::Deserialize;
use serde_json::Value;

use crate::formula::{Scope, value_of};
use crate::number;
use crate::text::Words;

/// A picture to send, with what it shows in a few words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub png: Vec<u8>,
    pub title: String,
}

#[derive(Deserialize)]
struct Colors {
    light: Vec<String>,
}

/// Part of the program and read by a test: it cannot be invalid here.
#[allow(clippy::expect_used)]
static COLORS: LazyLock<Vec<String>> = LazyLock::new(|| {
    let all: Colors = serde_json::from_str(include_str!("../../../contracts/answer-colors.json"))
        .expect("the colours of charts");
    all.light
});

static FONTS: LazyLock<usvg::FontdbResolver> = LazyLock::new(|| {
    let mut db = usvg::fontdb::Database::new();
    for font in [
        &include_bytes!("../fonts/NotoSans-Regular.ttf")[..],
        include_bytes!("../fonts/NotoSansArabic-Regular.ttf"),
        include_bytes!("../fonts/NotoSansArmenian-Regular.ttf"),
        include_bytes!("../fonts/NotoSansGeorgian-Regular.ttf"),
        include_bytes!("../fonts/NotoSansDevanagari-Regular.ttf"),
    ] {
        db.load_font_data(font.to_vec());
    }
    db.set_sans_serif_family("Noto Sans");
    usvg::FontdbResolver::new(move || db)
});

const WIDTH: f64 = 760.0;
const PAD: f64 = 24.0;
const INK: &str = "#25223a";
const MUTED: &str = "#6b6880";
const LINE: &str = "#e4e2ee";
/// Points and labels past this are for a screen.
const MOST: usize = 400;

pub(crate) struct Series {
    pub name: String,
    pub points: Vec<(f64, Option<f64>)>,
}

pub(crate) struct Chart {
    pub kind: String,
    pub title: String,
    pub series: Vec<Series>,
    /// What the names across stand for, and the values.
    pub across: String,
    pub up: String,
    pub labelled: bool,
    labels: Vec<String>,
    others: &'static str,
    unit: Option<String>,
    decimals: Option<u64>,
}

pub(crate) fn colour(i: usize) -> &'static str {
    &COLORS[i % COLORS.len()]
}

fn escaped(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .fold(String::new(), |mut out, c| {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                _ => out.push(c),
            }
            out
        })
}

/// A name cut to what its place can hold.
fn short(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_owned();
    }
    let cut: String = text.chars().take(most.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

fn words(x: f64, y: f64, anchor: &str, fill: &str, size: f64, text: &str) -> String {
    format!(
        r#"<text x="{x:.1}" y="{y:.1}" text-anchor="{anchor}" fill="{fill}" font-size="{size}">{}</text>"#,
        escaped(text)
    )
}

fn rect(x: f64, y: f64, w: f64, h: f64, fill: &str, round: f64) -> String {
    format!(
        r#"<rect x="{x:.1}" y="{y:.1}" width="{:.1}" height="{:.1}" rx="{round}" fill="{fill}"/>"#,
        w.max(0.0),
        h.max(0.0)
    )
}

/// Round values from at or under the least to at or over the most.
fn ticks(low: f64, high: f64) -> Vec<f64> {
    let span = if high > low {
        high - low
    } else {
        high.abs().max(1.0)
    };
    let rough = span / 4.0;
    let power = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .map(|m| m * power)
        .find(|s| *s >= rough)
        .unwrap_or(10.0 * power);
    let mut at = (low / step).floor() * step;
    let mut out = vec![at];
    while at < high - step * 1e-9 && out.len() < 12 {
        at += step;
        out.push(at);
    }
    if out.len() == 1 {
        out.push(at + step);
    }
    out
}

#[allow(clippy::cast_precision_loss)] // a few hundred at most
fn f(n: usize) -> f64 {
    n as f64
}

impl Chart {
    pub fn read(data: &Value, scope: &Scope, words: &Words) -> Self {
        let text = |v: &Value| v.as_str().unwrap_or_default().trim().to_owned();
        let labels: Vec<String> = data["labels"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MOST)
            .map(|l| l.as_str().map_or_else(|| l.to_string(), str::to_owned))
            .collect();
        let labelled = data["labels"].is_array();
        let all = data["series"].as_array().map_or(&[][..], Vec::as_slice);
        let up = text(&data["y"]["label"]);
        let with = |formula: &Value, x: f64| {
            let mut scope = scope.clone();
            scope.insert("x".into(), x);
            value_of(formula, &scope)
        };
        let series = all
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let points = if let Some(points) = s["points"].as_array() {
                    let pair = |p: &Value| Some((p[0].as_f64()?, p[1].as_f64()));
                    points.iter().filter_map(pair).take(MOST).collect()
                } else if let Some(values) = s["values"].as_array() {
                    let values = values.iter().take(MOST).enumerate();
                    values.map(|(i, v)| (f(i), value_of(v, scope))).collect()
                } else if labelled {
                    let at =
                        |(i, l): (usize, &Value)| (f(i), with(&s["formula"], l.as_f64().unwrap_or(f(i))));
                    let labels = data["labels"].as_array().into_iter().flatten();
                    labels.take(MOST).enumerate().map(at).collect()
                } else {
                    let x = &data["x"];
                    let (from, to) = (
                        x["from"].as_f64().unwrap_or(0.0),
                        x["to"].as_f64().unwrap_or(10.0),
                    );
                    let count = x["steps"].as_u64().unwrap_or(20).clamp(1, 200);
                    let count = usize::try_from(count).unwrap_or(200);
                    (0..=count)
                        .map(|i| from + (to - from) * f(i) / f(count))
                        .map(|x| (x, with(&s["formula"], x)))
                        .collect()
                };
                let name = match text(&s["name"]) {
                    n if !n.is_empty() => n,
                    _ if all.len() > 1 => words.series.replace("{n}", &(i + 1).to_string()),
                    _ if !up.is_empty() => up.clone(),
                    _ => words.value.to_owned(),
                };
                Series { name, points }
            })
            .collect();
        Self {
            kind: text(&data["type"]),
            title: text(&data["title"]),
            series,
            across: text(&data["x"]["label"]),
            up,
            labelled,
            labels,
            others: words.others,
            unit: data["unit"].as_str().map(str::to_owned),
            decimals: data["decimals"].as_u64(),
        }
    }

    pub fn len(&self) -> usize {
        self.series.iter().map(|s| s.points.len()).max().unwrap_or(0)
    }

    pub fn label(&self, i: usize, locale: &str) -> String {
        if self.labelled {
            return self.labels.get(i).cloned().unwrap_or_default();
        }
        let x = self.series.iter().find_map(|s| s.points.get(i)).map(|p| p.0);
        x.map(|x| number::write(x, None, None, locale))
            .unwrap_or_default()
    }

    pub fn write(&self, n: f64, locale: &str) -> String {
        number::write(n, self.unit.as_deref(), self.decimals, locale)
    }

    fn values(&self) -> impl Iterator<Item = f64> + '_ {
        self.series
            .iter()
            .flat_map(|s| s.points.iter().filter_map(|p| p.1))
    }

    /// The picture, or `None` when there is nothing to draw or no font for its words.
    pub fn draw(&self, locale: &str) -> Option<Picture> {
        self.values().next()?;
        let mut top = PAD;
        let mut head = String::new();
        if !self.title.is_empty() {
            top += 20.0;
            head.push_str(&words(PAD, top, "start", INK, 20.0, &short(&self.title, 64)));
            top += 18.0;
        }
        let one = matches!(self.kind.as_str(), "pie" | "donut" | "funnel");
        if self.series.len() > 1 && !one && self.kind != "heatmap" {
            head.push_str(&self.legend(&mut top));
        }
        let (body, bottom) = match self.kind.as_str() {
            "pie" | "donut" | "funnel" => self.parts(top, locale)?,
            "radar" => self.radar(top, locale)?,
            "heatmap" => self.heat(top, locale),
            "bar" | "stacked" => self.bars(top, locale),
            _ => self.lines(top, locale),
        };
        let height = bottom + PAD;
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height:.0}" font-family="Noto Sans"><rect width="100%" height="100%" fill="white"/>{head}{body}</svg>"#
        );
        Some(Picture {
            png: png(&svg)?,
            title: self.title.clone(),
        })
    }

    /// The names of the series, on as many lines as they need.
    fn legend(&self, top: &mut f64) -> String {
        let mut out = String::new();
        let mut x = PAD;
        *top += 12.0;
        for (i, s) in self.series.iter().enumerate() {
            let name = short(&s.name, 28);
            let wide = 34.0 + f(name.chars().count()) * 7.8;
            if x + wide > WIDTH - PAD && x > PAD {
                x = PAD;
                *top += 22.0;
            }
            out.push_str(&rect(x, *top - 10.0, 11.0, 11.0, colour(i), 3.0));
            out.push_str(&words(x + 17.0, *top, "start", INK, 13.0, &name));
            x += wide;
        }
        *top += 16.0;
        out
    }

    /// The grid of the values, from left to right of `x0..x1`; returns where a value is.
    fn grid(
        &self,
        (low, high): (f64, f64),
        (top, bottom): (f64, f64),
        locale: &str,
    ) -> (String, f64, impl Fn(f64) -> f64 + use<>) {
        let marks = ticks(low, high);
        let (least, most) = (marks[0], marks[marks.len() - 1]);
        let y = move |v: f64| bottom - (v - least) / (most - least) * (bottom - top);
        let said: Vec<String> = marks.iter().map(|m| self.write(*m, locale)).collect();
        let longest = said.iter().map(|s| s.chars().count()).max().unwrap_or(1);
        let left = PAD + f(longest) * 7.2 + 10.0;
        let mut out = String::new();
        for (mark, text) in marks.iter().zip(&said) {
            let at = y(*mark);
            let _ = write!(
                out,
                r#"<line x1="{left:.1}" x2="{:.1}" y1="{at:.1}" y2="{at:.1}" stroke="{LINE}"/>"#,
                WIDTH - PAD
            );
            out.push_str(&words(left - 8.0, at + 4.0, "end", MUTED, 12.0, text));
        }
        (out, left, y)
    }

    /// Names under the plot, as many as there is room for.
    fn names(&self, count: usize, at: impl Fn(usize) -> f64, y: f64, room: f64, locale: &str) -> String {
        let longest = (0..count)
            .map(|i| self.label(i, locale).chars().count().min(16))
            .max();
        let every = (f(longest.unwrap_or(1)) * 7.4 + 12.0) / room.max(1.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 1 to a few hundred
        let every = every.ceil().max(1.0) as usize;
        (0..count)
            .step_by(every)
            .map(|i| {
                words(
                    at(i),
                    y,
                    "middle",
                    MUTED,
                    12.0,
                    &short(&self.label(i, locale), 16),
                )
            })
            .collect()
    }

    fn axes(&self, bottom: &mut f64) -> String {
        let said: Vec<&str> = [&self.up, &self.across]
            .into_iter()
            .map(String::as_str)
            .filter(|s| !s.is_empty())
            .collect();
        if said.is_empty() {
            return String::new();
        }
        *bottom += 20.0;
        words(
            WIDTH / 2.0,
            *bottom,
            "middle",
            MUTED,
            12.0,
            &short(&said.join(" / "), 90),
        )
    }

    fn lines(&self, top: f64, locale: &str) -> (String, f64) {
        let plot = top + 320.0;
        let (mut low, high) = self
            .values()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                (a.min(v), b.max(v))
            });
        // A filled surface is measured from zero; so is a line that is not far from it.
        if self.kind == "area" || (low > 0.0 && low < high * 0.6) {
            low = low.min(0.0);
        }
        let (mut out, left, y) = self.grid((low, high.max(low)), (top + 8.0, plot), locale);
        let free = self.kind == "scatter" && !self.labelled;
        let xs = || self.series.iter().flat_map(|s| s.points.iter().map(|p| p.0));
        let (from, to) = xs().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
            (a.min(v), b.max(v))
        });
        let right = WIDTH - PAD - 14.0;
        let start = left + 14.0;
        let x = |v: f64| {
            if to > from {
                start + (v - from) / (to - from) * (right - start)
            } else {
                f64::midpoint(start, right)
            }
        };
        for (i, s) in self.series.iter().enumerate() {
            let c = colour(i);
            let known = || s.points.iter().filter_map(|(px, py)| Some((x(*px), y((*py)?))));
            if self.kind != "scatter" {
                // A value that is missing leaves a hole.
                let runs = s.points.split(|p| p.1.is_none()).filter(|r| !r.is_empty());
                for run in runs {
                    let path: Vec<String> = run
                        .iter()
                        .filter_map(|(px, py)| Some(format!("{:.1} {:.1}", x(*px), y((*py)?))))
                        .collect();
                    let path = format!("M{}", path.join("L"));
                    if self.kind == "area" {
                        let (a, b) = (x(run[0].0), x(run[run.len() - 1].0));
                        let floor = y(0.0).min(plot);
                        let _ = write!(
                            out,
                            r#"<path d="{path}L{b:.1} {floor:.1}L{a:.1} {floor:.1}Z" fill="{c}" fill-opacity="0.18"/>"#
                        );
                    }
                    let _ = write!(
                        out,
                        r#"<path d="{path}" fill="none" stroke="{c}" stroke-width="2.5" stroke-linejoin="round" stroke-linecap="round"/>"#
                    );
                }
            }
            if self.kind == "scatter" || s.points.len() <= 24 {
                for (px, py) in known() {
                    let _ = write!(
                        out,
                        r#"<circle cx="{px:.1}" cy="{py:.1}" r="4.5" fill="{c}" stroke="white" stroke-width="1.5"/>"#
                    );
                }
            }
        }
        let mut bottom = plot + 20.0;
        if free {
            for mark in ticks(from, to).into_iter().filter(|m| (from..=to).contains(m)) {
                let text = number::write(mark, None, None, locale);
                out.push_str(&words(x(mark), bottom, "middle", MUTED, 12.0, &text));
            }
        } else {
            let points = self.series.iter().max_by_key(|s| s.points.len());
            let points = points.map_or(&[][..], |s| &s.points);
            let room = (right - start) / f(points.len().saturating_sub(1).max(1));
            out.push_str(&self.names(points.len(), |i| x(points[i].0), bottom, room, locale));
        }
        out.push_str(&self.axes(&mut bottom));
        (out, bottom)
    }

    fn bars(&self, top: f64, locale: &str) -> (String, f64) {
        let count = self.len().min(60);
        let stacked = self.kind == "stacked";
        let value = |s: &Series, i: usize| s.points.get(i).and_then(|p| p.1).unwrap_or(0.0);
        let (mut low, mut high) = (0f64, 0f64);
        for i in 0..count {
            let all = self.series.iter().map(|s| value(s, i));
            if stacked {
                high = high.max(all.clone().filter(|v| *v > 0.0).sum());
                low = low.min(all.filter(|v| *v < 0.0).sum());
            } else {
                high = all.clone().fold(high, f64::max);
                low = all.fold(low, f64::min);
            }
        }
        let plot = top + 320.0;
        let (mut out, left, y) = self.grid((low, high), (top + 8.0, plot), locale);
        let room = (WIDTH - PAD - left) / f(count.max(1));
        let lanes = if stacked { 1.0 } else { f(self.series.len()) };
        let wide = (room * 0.76 / lanes).min(44.0);
        for i in 0..count {
            let middle = left + room * (f(i) + 0.5);
            let (mut above, mut under) = (0.0, 0.0);
            for (n, s) in self.series.iter().enumerate() {
                let v = value(s, i);
                let (x, from) = if stacked {
                    let from = if v >= 0.0 { above } else { under };
                    if v >= 0.0 {
                        above += v;
                    } else {
                        under += v;
                    }
                    (middle - wide / 2.0, from)
                } else {
                    (middle + (f(n) - lanes / 2.0) * wide, 0.0)
                };
                let (a, b) = (y(from), y(from + v));
                let tall = (a - b).abs() - if stacked { 1.5 } else { 0.0 };
                out.push_str(&rect(x + 1.0, a.min(b), wide - 2.0, tall, colour(n), 2.0));
                // With one series and a few bars, the value is read on its bar.
                if self.series.len() == 1 && count <= 12 {
                    out.push_str(&words(
                        middle,
                        b.min(a) - 6.0,
                        "middle",
                        INK,
                        12.0,
                        &self.write(v, locale),
                    ));
                }
            }
        }
        let mut bottom = plot + 20.0;
        out.push_str(&self.names(count, |i| left + room * (f(i) + 0.5), bottom, room, locale));
        out.push_str(&self.axes(&mut bottom));
        (out, bottom)
    }

    /// A circle, a ring or a funnel, with the name and the value of each part beside it.
    fn parts(&self, top: f64, locale: &str) -> Option<(String, f64)> {
        let points = &self.series.first()?.points;
        let mut all: Vec<(String, f64)> = (0..points.len())
            .filter_map(|i| Some((self.label(i, locale), points[i].1.filter(|v| *v > 0.0)?)))
            .collect();
        if self.kind != "funnel" {
            all.sort_by(|a, b| b.1.total_cmp(&a.1));
        }
        if all.len() > COLORS.len() {
            let rest = all.split_off(COLORS.len() - 1);
            all.push((self.others.to_owned(), rest.iter().map(|p| p.1).sum()));
        }
        let whole: f64 = all.iter().map(|p| p.1).sum();
        let most = all.iter().map(|p| p.1).fold(0.0, f64::max);
        if all.is_empty() || whole <= 0.0 {
            return None;
        }
        let size = 250.0;
        let (cx, cy, r) = (PAD + 30.0 + size / 2.0, top + 12.0 + size / 2.0, size / 2.0);
        let mut out = String::new();
        let mut from = -std::f64::consts::FRAC_PI_2;
        let tall = size / f(all.len());
        for (i, (_, v)) in all.iter().enumerate() {
            if self.kind == "funnel" {
                let next = all.get(i + 1).map_or(*v * 0.6, |n| n.1);
                let (a, b) = (v / most * r, next / most * r);
                let (y0, y1) = (cy - r + tall * f(i), cy - r + tall * f(i + 1) - 2.0);
                let _ = write!(
                    out,
                    r#"<path d="M{:.1} {y0:.1}L{:.1} {y0:.1}L{:.1} {y1:.1}L{:.1} {y1:.1}Z" fill="{}"/>"#,
                    cx - a,
                    cx + a,
                    cx + b,
                    cx - b,
                    colour(i)
                );
                continue;
            }
            if all.len() == 1 {
                let _ = write!(
                    out,
                    r#"<circle cx="{cx}" cy="{cy}" r="{r}" fill="{}"/>"#,
                    colour(i)
                );
                continue;
            }
            let to = from + v / whole * std::f64::consts::TAU;
            let large = u8::from(to - from > std::f64::consts::PI);
            let _ = write!(
                out,
                r#"<path d="M{cx:.1} {cy:.1}L{:.1} {:.1}A{r} {r} 0 {large} 1 {:.1} {:.1}Z" fill="{}" stroke="white" stroke-width="2"/>"#,
                cx + r * from.cos(),
                cy + r * from.sin(),
                cx + r * to.cos(),
                cy + r * to.sin(),
                colour(i)
            );
            from = to;
        }
        if self.kind == "donut" {
            let _ = write!(
                out,
                r#"<circle cx="{cx}" cy="{cy}" r="{:.1}" fill="white"/>"#,
                r * 0.64
            );
            out.push_str(&words(
                cx,
                cy + 7.0,
                "middle",
                INK,
                20.0,
                &self.write(whole, locale),
            ));
        }
        let x = cx + r + 48.0;
        let mut y = cy - f(all.len()) * 15.0 + 16.0;
        for (i, (name, v)) in all.iter().enumerate() {
            out.push_str(&rect(x, y - 11.0, 12.0, 12.0, colour(i), 3.0));
            out.push_str(&words(x + 20.0, y, "start", INK, 14.0, &short(name, 24)));
            let mut said = self.write(*v, locale);
            if self.kind != "funnel" {
                let part = number::write(v / whole * 100.0, Some("%"), Some(0), locale);
                let _ = write!(said, "  ({part})");
            }
            out.push_str(&words(WIDTH - PAD, y, "end", MUTED, 14.0, &said));
            y += 30.0;
        }
        Some((out, cy + r))
    }

    fn radar(&self, top: f64, locale: &str) -> Option<(String, f64)> {
        let count = self.len();
        let most = self.values().fold(0.0, f64::max);
        if count < 3 || most <= 0.0 {
            return None;
        }
        let (cx, cy, r) = (WIDTH / 2.0, top + 180.0, 145.0);
        let at = |i: usize, part: f64| {
            let turn = f(i) / f(count) * std::f64::consts::TAU - std::f64::consts::FRAC_PI_2;
            (cx + r * part * turn.cos(), cy + r * part * turn.sin())
        };
        let ring = |part: &dyn Fn(usize) -> f64| {
            let points: Vec<String> = (0..count)
                .map(|i| at(i, part(i)))
                .map(|(x, y)| format!("{x:.1},{y:.1}"))
                .collect();
            points.join(" ")
        };
        let mut out = String::new();
        for part in [0.25, 0.5, 0.75, 1.0] {
            let _ = write!(
                out,
                r#"<polygon points="{}" fill="none" stroke="{LINE}"/>"#,
                ring(&|_| part)
            );
        }
        for i in 0..count {
            let (x, y) = at(i, 1.0);
            let _ = write!(
                out,
                r#"<line x1="{cx}" y1="{cy}" x2="{x:.1}" y2="{y:.1}" stroke="{LINE}"/>"#
            );
            let (x, y) = at(i, 1.1);
            let anchor = match x - cx {
                d if d > 8.0 => "start",
                d if d < -8.0 => "end",
                _ => "middle",
            };
            out.push_str(&words(
                x,
                y + 4.0,
                anchor,
                MUTED,
                12.0,
                &short(&self.label(i, locale), 24),
            ));
        }
        for (n, s) in self.series.iter().enumerate() {
            let value = |i: usize| s.points.get(i).and_then(|p| p.1).unwrap_or(0.0).max(0.0) / most;
            let _ = write!(
                out,
                r#"<polygon points="{}" fill="{c}" fill-opacity="0.14" stroke="{c}" stroke-width="2.5" stroke-linejoin="round"/>"#,
                ring(&value),
                c = colour(n)
            );
        }
        Some((out, cy + r + 18.0))
    }

    /// Values as shades of one colour: a row per series.
    fn heat(&self, top: f64, locale: &str) -> (String, f64) {
        let count = self.len().min(24);
        let (low, high) = self
            .values()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                (a.min(v), b.max(v))
            });
        let longest = self.series.iter().map(|s| s.name.chars().count().min(20)).max();
        let left = PAD + f(longest.unwrap_or(0)) * 7.6 + 12.0;
        let room = (WIDTH - PAD - left) / f(count.max(1));
        let mut y = top + 16.0;
        let mut out = self.names(count, |i| left + room * (f(i) + 0.5), y, room, locale);
        y += 10.0;
        for s in &self.series {
            out.push_str(&words(
                left - 10.0,
                y + 22.0,
                "end",
                MUTED,
                12.0,
                &short(&s.name, 20),
            ));
            for i in 0..count {
                let Some(v) = s.points.get(i).and_then(|p| p.1) else {
                    continue;
                };
                let part = if high > low { (v - low) / (high - low) } else { 1.0 };
                let x = left + room * f(i);
                let _ = write!(
                    out,
                    r#"<rect x="{:.1}" y="{y:.1}" width="{:.1}" height="33" rx="5" fill="{}" fill-opacity="{:.2}"/>"#,
                    x + 1.0,
                    (room - 2.0).max(1.0),
                    colour(0),
                    0.1 + part * 0.6
                );
                let said = self.write(v, locale);
                if f(said.chars().count()) * 7.0 < room {
                    out.push_str(&words(x + room / 2.0, y + 21.0, "middle", INK, 12.0, &said));
                }
            }
            y += 35.0;
        }
        (out, y)
    }
}

/// Our own drawing as a PNG, twice as large so that it is sharp on a phone. Nothing outside of it is
/// read: there is no link in it, and only our fonts.
pub(crate) fn png(svg: &str) -> Option<Vec<u8>> {
    let options = usvg::Options {
        font_family: "Noto Sans".into(),
        ..usvg::Options::default()
    };
    let resolvers = usvg::Resolvers {
        font: &*FONTS,
        ..usvg::Resolvers::default()
    };
    let tree = usvg::Tree::from_str(svg, &options, &resolvers)
        .inspect_err(|e| tracing::warn!(error = %e, "a chart could not be read back"))
        .ok()?;
    if missing_letters(tree.root()) {
        return None;
    }
    let size = tree.size().to_int_size().scale_by(2.0)?;
    let mut page = tiny_skia::Pixmap::new(size.width(), size.height())?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(2.0, 2.0),
        &mut page.as_mut(),
    );
    page.encode_png()
        .inspect_err(|e| tracing::warn!(error = %e, "a chart could not be written"))
        .ok()
}

/// Whether a letter has no shape in our fonts: it would be an empty box.
fn missing_letters(group: &usvg::Group) -> bool {
    group.children().iter().any(|node| match node {
        usvg::Node::Group(g) => missing_letters(g),
        usvg::Node::Text(t) => t
            .layouted()
            .iter()
            .flat_map(|span| &span.positioned_glyphs)
            .any(|glyph| glyph.id.0 == 0),
        _ => false,
    })
}
