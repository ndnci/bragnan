//! Puts a wish into the words of one model.
//!
//! Every model has its own names for the same things (`duration`, `duration_secs`,
//! `music_length_ms`…) and its own limits. Its schema, as the service publishes it, says which:
//! what was asked for goes into the field that means it, as the closest value the model takes. What
//! a model needs and does not get is said before anything is sent, so before anything is paid.

use serde_json::{Map, Value, json};

use super::{Picture, Shape, Wish, told};
use crate::{ErrorKind, ProviderError};

const WORDS: [&str; 3] = ["prompt", "promptText", "text"];
const LYRICS: [&str; 3] = ["lyrics", "lyrics_text", "lyrics_prompt"];
const INSTRUMENTAL: [&str; 3] = ["force_instrumental", "instrumental", "is_instrumental"];
const SHAPES: [&str; 4] = ["aspect_ratio", "ratio", "image_size", "size"];
const COUNTS: [&str; 6] = [
    "num_images",
    "number_of_images",
    "num_outputs",
    "outputCount",
    "n",
    "max_images",
];
/// The name of a length and how many of its units a second is.
const LENGTHS: [(&str, f64); 6] = [
    ("duration", 1.0),
    ("duration_seconds", 1.0),
    ("duration_secs", 1.0),
    ("seconds_total", 1.0),
    ("seconds", 1.0),
    ("music_length_ms", 1000.0),
];
/// Fields for several pictures, then for one.
const PICTURES: [&str; 8] = [
    "image_urls",
    "images",
    "input_images",
    "image_input",
    "referenceImages",
    "image_ref",
    "reference_images",
    "reference_image_urls",
];
const PICTURE: [&str; 4] = ["image_url", "input_image", "image", "input_image_url"];
/// The first image of a video.
const FIRST: [&str; 10] = [
    "start_frame",
    "start_image_url",
    "first_frame_url",
    "first_frame_image_url",
    "start_image",
    "first_frame_image",
    "first_frame",
    "promptImage",
    "image_url",
    "image",
];
/// About the size pictures and videos are made in when a model lists sizes: models that make
/// larger ones are asked for them by name.
const PIXELS: f64 = 1_000_000.0;

/// How a service wants a picture: as a text (an address, a data: address, base64) and, where it
/// asks for an object, as that.
pub(super) struct Shown {
    pub text: String,
    pub object: Value,
}

pub(super) fn data_url(p: &Picture) -> Shown {
    let text = p.data_url();
    Shown {
        object: json!({ "uri": text }),
        text,
    }
}

/// What a field takes.
#[derive(Default)]
struct Field {
    text: bool,
    object: bool,
    boolean: bool,
    list: Option<(bool, usize)>,
    choices: Vec<Value>,
    number: Option<(f64, f64)>,
    longest: Option<usize>,
    default: bool,
}

impl Field {
    /// Reads a schema through its references and alternatives.
    fn read(&mut self, root: &Value, v: &Value, depth: u8) {
        if depth == 0 {
            return;
        }
        if let Some(target) = v
            .get("$ref")
            .and_then(Value::as_str)
            .and_then(|r| root.pointer(r.trim_start_matches('#')))
        {
            self.read(root, target, depth - 1);
        }
        for k in ["anyOf", "oneOf", "allOf"] {
            for one in v.get(k).and_then(Value::as_array).into_iter().flatten() {
                self.read(root, one, depth - 1);
            }
        }
        self.default |= v.get("default").is_some_and(|d| !d.is_null());
        let listed = v.get("enum").and_then(Value::as_array);
        self.choices.extend(listed.into_iter().flatten().cloned());
        self.choices.extend(v.get("const").cloned());
        let closed = listed.is_some() || v.get("const").is_some();
        let number = |k: &str| v.get(k).and_then(Value::as_f64);
        match v.get("type").and_then(Value::as_str) {
            Some("string") if !closed => {
                self.text = true;
                let max = v.get("maxLength").and_then(Value::as_u64).map(|n| n as usize);
                self.longest = self.longest.max(max);
            }
            Some("integer" | "number") if !closed => {
                self.number = Some((
                    number("minimum").unwrap_or(0.0),
                    number("maximum").unwrap_or(f64::MAX),
                ));
            }
            Some("boolean") => self.boolean = true,
            Some("object") => self.object = true,
            Some("array") => {
                let mut item = Field::default();
                if let Some(items) = v.get("items") {
                    item.read(root, items, depth - 1);
                }
                let max = v.get("maxItems").and_then(Value::as_u64).unwrap_or(u64::MAX);
                self.list = Some((
                    item.object && !item.text,
                    usize::try_from(max).unwrap_or(usize::MAX),
                ));
            }
            _ => {}
        }
    }

    /// The value for a length, the closest the model takes.
    fn length(&self, wanted: f64) -> Option<Value> {
        let seconds = |c: &Value| {
            c.as_f64().or_else(|| {
                let s = c.as_str()?;
                s.strip_suffix('s').unwrap_or(s).parse().ok()
            })
        };
        let closest = self
            .choices
            .iter()
            .filter_map(|c| Some((c, (seconds(c)? - wanted).abs())))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((c, _)) = closest {
            return Some(c.clone());
        }
        let (min, max) = self.number?;
        let n = wanted.clamp(min, max.max(min));
        Some(if n.fract() == 0.0 {
            json!(n as i64)
        } else {
            json!(n)
        })
    }

    /// The closest frame, of about a million pixels when sizes are listed.
    fn shape(&self, shape: Shape) -> Option<Value> {
        let (w, h) = parts(shape.ratio())?;
        let wanted = w / h;
        self.choices
            .iter()
            .filter_map(|c| {
                let (w, h) = frame(c.as_str()?)?;
                let far = ((w / h / wanted).ln().abs() / 0.04).floor();
                let size = if w > 100.0 {
                    (w * h / PIXELS).ln().abs()
                } else {
                    0.0
                };
                Some((c, far * 100.0 + size))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(c, _)| c.clone())
    }
}

fn parts(s: &str) -> Option<(f64, f64)> {
    let (w, h) = s.split_once([':', 'x', '*', '_'])?;
    let (w, h): (f64, f64) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
    (w > 0.0 && h > 0.0).then_some((w, h))
}

/// A frame in any of its usual names: `16:9`, `1024x1536`, `landscape_4_3`, `square_hd`.
fn frame(s: &str) -> Option<(f64, f64)> {
    if let Some(r) = s.strip_prefix("portrait_") {
        // Named by its longer side first or not: upright either way.
        return parts(r).map(|(a, b)| (a.min(b), a.max(b)));
    }
    if let Some(r) = s.strip_prefix("landscape_") {
        return parts(r).map(|(a, b)| (a.max(b), a.min(b)));
    }
    if s == "square" || s == "square_hd" {
        return Some((1.0, 1.0));
    }
    parts(s)
}

/// Sides for models that take a width and a height, all multiples of 32.
fn sides(shape: Shape) -> (u32, u32) {
    match shape {
        Shape::Square => (1024, 1024),
        Shape::Landscape => (1248, 832),
        Shape::Portrait => (832, 1248),
        Shape::Wide => (1344, 768),
        Shape::Tall => (768, 1344),
    }
}

fn bad(m: impl Into<String>) -> ProviderError {
    ProviderError::new(ErrorKind::BadRequest, m)
}

/// The schema of one model's request. References in `fields` point into `root`.
#[derive(Clone, Copy)]
pub(super) struct Form<'a> {
    pub root: &'a Value,
    pub fields: &'a Value,
}

/// What to send, and how many of the wanted images it makes.
pub(super) struct Filled {
    pub body: Map<String, Value>,
    pub makes: u8,
}

impl<'a> Form<'a> {
    /// A schema that refers to nothing else.
    pub(super) fn plain(fields: &'a Value) -> Self {
        Self { root: fields, fields }
    }

    fn field(&self, name: &str) -> Option<Field> {
        let v = self.fields.get("properties")?.get(name)?;
        let mut f = Field::default();
        f.read(self.root, v, 8);
        Some(f)
    }

    fn first<'n>(&self, names: &[&'n str]) -> Option<(&'n str, Field)> {
        names.iter().find_map(|n| Some((*n, self.field(n)?)))
    }

    fn required(&self) -> impl Iterator<Item = &'a str> {
        let list = self.fields.get("required").and_then(Value::as_array);
        list.into_iter().flatten().filter_map(Value::as_str)
    }

    fn needs(&self, name: &str) -> bool {
        self.required().any(|r| r == name)
    }

    /// Whether the model can start from pictures.
    pub(super) fn sees(&self, video: bool) -> bool {
        let one: &[&str] = if video { &FIRST } else { &PICTURE };
        self.first(one).is_some() || self.first(&PICTURES).is_some()
    }

    pub(super) fn fill(
        &self,
        wish: &Wish,
        show: impl Fn(&Picture) -> Shown,
    ) -> Result<Filled, ProviderError> {
        let mut body = Map::new();
        let mut makes = 1;
        // What the model has no field for is said in the description.
        let mut rest = wish.clone();
        self.length(wish, &mut rest, &mut body);
        if let Wish::Music {
            lyrics, instrumental, ..
        } = wish
        {
            if let (Some(l), Some((name, f))) = (lyrics, self.first(&LYRICS)) {
                within(l, &f, "lyrics")?;
                body.insert(name.into(), json!(l));
                if let Wish::Music { lyrics, .. } = &mut rest {
                    *lyrics = None;
                }
            }
            if *instrumental && let Some((name, _)) = self.first(&INSTRUMENTAL).filter(|(_, f)| f.boolean) {
                body.insert(name.into(), json!(true));
                if let Wish::Music { instrumental, .. } = &mut rest {
                    *instrumental = false;
                }
            }
        }
        let (name, f) = self
            .first(&WORDS)
            .ok_or_else(|| bad("this model takes no description"))?;
        let words = told(&rest);
        within(&words, &f, "description")?;
        body.insert(name.into(), json!(words));
        self.shape(wish, &mut body);
        if let Wish::Image {
            count, transparent, ..
        } = wish
        {
            if *count > 1
                && let Some((name, f)) = self.first(&COUNTS)
            {
                let most = f.number.map_or(1.0, |(_, max)| max.min(f64::from(*count)));
                makes = most.max(1.0) as u8;
                body.insert(name.into(), json!(makes));
            }
            let clear = json!("transparent");
            if *transparent
                && self
                    .field("background")
                    .is_some_and(|f| f.choices.contains(&clear))
            {
                body.insert("background".into(), clear);
            }
        }
        self.pictures(wish, show, &mut body)?;
        self.complete(&body)?;
        Ok(Filled { body, makes })
    }

    fn length(&self, wish: &Wish, rest: &mut Wish, body: &mut Map<String, Value>) {
        let usual = match wish {
            Wish::Music { .. } => 60,
            _ => 5,
        };
        for (name, units) in LENGTHS {
            let Some(f) = self.field(name) else { continue };
            let wanted = wish
                .seconds()
                .or_else(|| (self.needs(name) && !f.default).then_some(usual));
            let Some(v) = wanted.and_then(|s| f.length(f64::from(s) * units)) else {
                return;
            };
            body.insert(name.into(), v);
            if let Wish::Video { seconds, .. } | Wish::Music { seconds, .. } | Wish::Sound { seconds, .. } =
                rest
            {
                *seconds = None;
            }
            return;
        }
    }

    fn shape(&self, wish: &Wish, body: &mut Map<String, Value>) {
        let (shape, usual) = match wish {
            Wish::Image { shape, .. } => (*shape, Shape::Square),
            Wish::Video { shape, .. } => (*shape, Shape::Wide),
            _ => return,
        };
        for name in SHAPES {
            let Some(f) = self.field(name) else { continue };
            let wanted = shape.or_else(|| (self.needs(name) && !f.default).then_some(usual));
            if let Some(v) = wanted.and_then(|s| f.shape(s)) {
                body.insert(name.into(), v);
                return;
            }
        }
        let side = |n| self.field(n).is_some_and(|f| f.number.is_some());
        if let Some(s) = shape
            && side("width")
            && side("height")
        {
            let (w, h) = sides(s);
            body.insert("width".into(), json!(w));
            body.insert("height".into(), json!(h));
        }
    }

    fn pictures(
        &self,
        wish: &Wish,
        show: impl Fn(&Picture) -> Shown,
        body: &mut Map<String, Value>,
    ) -> Result<(), ProviderError> {
        let given = wish.pictures();
        if given.is_empty() {
            return Ok(());
        }
        let video = matches!(wish, Wish::Video { .. });
        let one = self.first(if video { &FIRST } else { &PICTURE });
        let many = self.first(&PICTURES);
        let too_many = |n: usize| {
            bad(format!(
                "this model starts from {n} picture{} at most",
                if n == 1 { "" } else { "s" }
            ))
        };
        // The first image of a video comes first; an image may take after several pictures.
        let (name, f) = match (one, many) {
            (Some(o), _) if video => o,
            (_, Some(m)) => m,
            (Some(o), _) => o,
            _ => {
                return Err(bad(
                    "this model creates from a description only, not from a picture",
                ));
            }
        };
        if (f.text || f.object) && (given.len() == 1 || f.list.is_none()) {
            let value = |p| {
                let s = show(p);
                if f.text { json!(s.text) } else { s.object }
            };
            body.insert(name.into(), value(&given[0]));
            // `input_image`, `input_image_2`, `input_image_3`…
            for (i, p) in given.iter().enumerate().skip(1) {
                let next = format!("{name}_{}", i + 1);
                if self.field(&next).is_none() {
                    return Err(too_many(i));
                }
                body.insert(next, value(p));
            }
            return Ok(());
        }
        let Some((objects, max)) = f.list else {
            return Err(bad("this model takes pictures in a way that is not known"));
        };
        if given.len() > max {
            return Err(too_many(max));
        }
        let list = given.iter().map(show);
        let list: Value = if objects {
            list.map(|s| s.object).collect()
        } else {
            list.map(|s| s.text).collect()
        };
        body.insert(name.into(), list);
        Ok(())
    }

    /// Everything the model asks for is there, or it says what is missing.
    fn complete(&self, body: &Map<String, Value>) -> Result<(), ProviderError> {
        for name in self.required() {
            if body.contains_key(name) || self.field(name).is_some_and(|f| f.default) {
                continue;
            }
            return Err(bad(if LYRICS.contains(&name) {
                "this model sings: it needs lyrics".into()
            } else if PICTURES.contains(&name) || PICTURE.contains(&name) || FIRST.contains(&name) {
                "this model starts from a picture: one must be given".to_owned()
            } else {
                let name: String = name.chars().take(60).collect();
                format!("this model needs a setting that cannot be given here: {name}")
            }));
        }
        Ok(())
    }
}

fn within(text: &str, f: &Field, what: &str) -> Result<(), ProviderError> {
    match f.longest {
        Some(max) if text.chars().count() > max => Err(bad(format!(
            "the {what} must be at most {max} characters for this model"
        ))),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn video(seconds: Option<u32>, shape: Option<Shape>, from: bool) -> Wish {
        Wish::Video {
            prompt: "a boat".into(),
            seconds,
            shape,
            from: from.then(picture),
        }
    }

    fn picture() -> Picture {
        Picture {
            mime: "image/png".into(),
            bytes: b"from".to_vec(),
        }
    }

    fn image(count: u8, shape: Option<Shape>, pictures: usize) -> Wish {
        Wish::Image {
            prompt: "a boat".into(),
            count,
            shape,
            from: vec![picture(); pictures],
            transparent: true,
        }
    }

    fn fill(fields: &Value, wish: &Wish) -> Result<Value, String> {
        Form::plain(fields)
            .fill(wish, data_url)
            .map(|f| Value::Object(f.body))
            .map_err(|e| e.message)
    }

    #[test]
    fn a_length_is_the_closest_the_model_films() {
        let of = |duration: Value, seconds| {
            let fields = json!({ "required": ["prompt", "duration"],
                "properties": { "prompt": { "type": "string" }, "duration": duration } });
            fill(&fields, &video(seconds, None, false)).unwrap()["duration"].clone()
        };
        let named = json!({ "type": "string", "enum": ["4s", "6s", "8s"] });
        assert_eq!(of(named.clone(), Some(7)), "6s");
        assert_eq!(of(named, Some(60)), "8s");
        let range = json!({ "anyOf": [{ "type": "integer", "minimum": 4, "maximum": 15 },
                                      { "type": "string", "const": "auto" }] });
        assert_eq!(of(range.clone(), Some(60)), 15);
        assert_eq!(of(range.clone(), Some(2)), 4);
        // Needed and not said: a usual one.
        assert_eq!(of(range, None), 5);
    }

    #[test]
    fn a_frame_is_found_under_every_name() {
        let of = |ratio: Value, shape| {
            let fields = json!({ "properties": { "prompt": { "type": "string" }, "ratio": ratio } });
            fill(&fields, &video(None, Some(shape), false)).unwrap()["ratio"].clone()
        };
        let sizes = json!({ "enum": ["3840:2160", "1280:720", "720:1280", "960:960"] });
        assert_eq!(of(sizes.clone(), Shape::Wide), "1280:720");
        assert_eq!(of(sizes.clone(), Shape::Portrait), "720:1280");
        assert_eq!(of(sizes, Shape::Square), "960:960");
        let names = json!({ "anyOf": [{ "type": "object" },
            { "type": "string", "enum": ["square_hd", "portrait_4_3", "portrait_16_9", "landscape_16_9"] }] });
        assert_eq!(of(names.clone(), Shape::Tall), "portrait_16_9");
        assert_eq!(of(names.clone(), Shape::Portrait), "portrait_4_3");
        assert_eq!(of(names, Shape::Wide), "landscape_16_9");
        assert_eq!(
            of(json!({ "enum": ["auto", "16x9", "1x1"] }), Shape::Landscape),
            "16x9"
        );
    }

    #[test]
    fn a_schema_is_read_through_its_references() {
        // As Replicate publishes them.
        let root = json!({ "components": { "schemas": {
            "aspect_ratio": { "type": "string", "enum": ["1:1", "16:9", "9:16"] },
            "Input": { "required": ["prompt"], "properties": {
                "prompt": { "type": "string" },
                "aspect_ratio": { "allOf": [{ "$ref": "#/components/schemas/aspect_ratio" }], "default": "1:1" },
                "input_images": { "type": "array", "items": { "type": "string", "format": "uri" }, "default": [] },
            } },
        } } });
        let form = Form {
            root: &root,
            fields: &root["components"]["schemas"]["Input"],
        };
        assert!(form.sees(false));
        let filled = form.fill(&image(1, Some(Shape::Tall), 2), data_url).unwrap();
        let url = picture().data_url();
        assert_eq!(
            Value::Object(filled.body),
            json!({ "prompt": "a boat", "aspect_ratio": "9:16", "input_images": [url, url] })
        );
    }

    #[test]
    fn pictures_go_where_the_model_takes_them() {
        let url = picture().data_url();
        let numbered = json!({ "properties": { "prompt": { "type": "string" },
            "input_image": { "type": "string" }, "input_image_2": { "type": "string" },
            "width": { "type": "integer" }, "height": { "type": "integer" } } });
        assert_eq!(
            fill(&numbered, &image(1, Some(Shape::Wide), 2)).unwrap(),
            json!({ "prompt": "a boat", "input_image": url, "input_image_2": url, "width": 1344, "height": 768 })
        );
        assert_eq!(
            fill(&numbered, &image(1, None, 3)).unwrap_err(),
            "this model starts from 2 pictures at most"
        );
        let objects = json!({ "properties": { "promptText": { "type": "string" },
            "referenceImages": { "type": "array", "maxItems": 1, "items": { "type": "object" } },
            "outputCount": { "type": "integer", "maximum": 2 },
            "background": { "enum": ["auto", "transparent"] } } });
        assert_eq!(
            fill(&objects, &image(4, None, 1)).unwrap(),
            json!({ "promptText": "a boat", "referenceImages": [{ "uri": url }], "outputCount": 2,
                    "background": "transparent" })
        );
        let words = json!({ "properties": { "prompt": { "type": "string" } } });
        assert!(
            fill(&words, &image(1, None, 1))
                .unwrap_err()
                .contains("from a description only")
        );
    }

    #[test]
    fn what_a_model_needs_is_said_before_anything_is_sent() {
        let of = |required: &str, kind: &str| {
            let mut fields = json!({ "required": ["prompt", required], "properties": { "prompt": { "type": "string", "maxLength": 10 } } });
            fields["properties"][required] = json!({ "type": kind });
            fields
        };
        let err = |fields: &Value| fill(fields, &video(None, None, false)).unwrap_err();
        assert!(err(&of("start_image_url", "string")).contains("starts from a picture"));
        assert!(err(&of("lyrics", "string")).contains("needs lyrics"));
        assert!(err(&of("trigger", "string")).contains("trigger"));
        let long = Wish::Sound {
            prompt: "a long rain".into(),
            seconds: None,
        };
        assert!(
            fill(&of("x", "string"), &long)
                .unwrap_err()
                .contains("at most 10 characters")
        );
    }

    #[test]
    fn music_is_told_what_has_no_field() {
        let wish = Wish::Music {
            prompt: "calm piano".into(),
            lyrics: Some("la la".into()),
            seconds: Some(90),
            instrumental: false,
        };
        let full = json!({ "properties": { "prompt": { "type": "string" },
            "lyrics_text": { "type": "string" }, "music_length_ms": { "type": "integer", "maximum": 60000 } } });
        assert_eq!(
            fill(&full, &wish).unwrap(),
            json!({ "prompt": "calm piano", "lyrics_text": "la la", "music_length_ms": 60000 })
        );
        let bare = json!({ "properties": { "prompt": { "type": "string" } } });
        let words = fill(&bare, &wish).unwrap()["prompt"].as_str().unwrap().to_owned();
        assert!(
            words.contains("about 90 seconds") && words.contains("la la"),
            "{words}"
        );
    }
}
