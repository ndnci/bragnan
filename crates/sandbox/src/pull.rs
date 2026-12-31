//! How far the download of an image is, from what the engine says of each of its layers. It never says how much
//! there is in all: a layer's size is known once its own download starts.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A line longer than this is not one of the engine's.
const LONGEST_LINE: usize = 64 * 1024;
/// How much of a layer its download is, in thousandths; the rest is putting it on the disk.
const DOWNLOAD: u64 = 900;

/// Where a download is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pull {
    pub received_bytes: u64,
    /// The layers of the image, and those that are in place.
    pub parts: u32,
    pub parts_done: u32,
    pub percent: u8,
}

#[derive(Debug, Default)]
struct Layer {
    received: u64,
    total: u64,
    downloaded: bool,
    done: bool,
}

impl Layer {
    /// How much of it is there, in thousandths.
    fn share(&self) -> u64 {
        if self.done {
            1000
        } else if self.downloaded {
            DOWNLOAD
        } else {
            (DOWNLOAD * self.received)
                .checked_div(self.total)
                .unwrap_or(0)
                .min(DOWNLOAD)
        }
    }
}

/// Reads the engine's stream of JSON lines, however it is cut.
#[derive(Debug, Default)]
pub struct Layers {
    line: Vec<u8>,
    layers: BTreeMap<String, Layer>,
}

impl Layers {
    /// Reads some more of the stream; where the download is now, when that says something new.
    pub fn feed(&mut self, chunk: &[u8]) -> Option<Pull> {
        let mut news = false;
        for &byte in chunk {
            if byte != b'\n' {
                if self.line.len() < LONGEST_LINE {
                    self.line.push(byte);
                }
                continue;
            }
            let line = std::mem::take(&mut self.line);
            news |= serde_json::from_slice::<Value>(&line).is_ok_and(|v| self.read(&v));
        }
        (news && !self.layers.is_empty()).then(|| self.now())
    }

    fn read(&mut self, v: &Value) -> bool {
        let (Some(id), Some(status)) = (v["id"].as_str(), v["status"].as_str()) else {
            return false;
        };
        let detail = |name: &str| v["progressDetail"][name].as_u64();
        // What else has a name is the image itself: "Pulling from bragnan-browser".
        if !matches!(
            status,
            "Pulling fs layer"
                | "Waiting"
                | "Downloading"
                | "Verifying Checksum"
                | "Download complete"
                | "Extracting"
                | "Pull complete"
                | "Already exists"
        ) {
            return false;
        }
        let layer = self.layers.entry(id.to_owned()).or_default();
        match status {
            "Downloading" => {
                layer.received = detail("current").unwrap_or(layer.received).max(layer.received);
                layer.total = detail("total").unwrap_or(layer.total);
            }
            "Verifying Checksum" | "Download complete" | "Extracting" => {
                layer.received = layer.received.max(layer.total);
                layer.downloaded = true;
            }
            "Pull complete" | "Already exists" => {
                layer.received = layer.received.max(layer.total);
                layer.done = true;
            }
            _ => {}
        }
        true
    }

    fn now(&self) -> Pull {
        let all = self.layers.values();
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        let shares: u64 = all.clone().map(Layer::share).sum();
        let percent = shares / (10 * u64::from(count(self.layers.len())).max(1));
        Pull {
            received_bytes: all.clone().map(|l| l.received).sum(),
            parts: count(self.layers.len()),
            parts_done: count(all.filter(|l| l.done).count()),
            percent: u8::try_from(percent).unwrap_or(100),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_download_says_how_far_it_is_however_its_stream_is_cut() {
        let said = concat!(
            r#"{"status":"Pulling from bragnan-browser","id":"1.0"}"#,
            "\n",
            r#"{"status":"Already exists","progressDetail":{},"id":"a"}"#,
            "\n",
            r#"{"status":"Pulling fs layer","progressDetail":{},"id":"b"}"#,
            "\n",
            r#"{"status":"Downloading","progressDetail":{"current":50,"total":100},"id":"b"}"#,
            "\n",
            "not a line of the engine\n",
            r#"{"status":"Downloading","progressDetail":{"current":80,"total":100},"id":"b"}"#,
            "\n",
        );
        for size in [1, 7, 4096] {
            let mut layers = Layers::default();
            let last = said.as_bytes().chunks(size).filter_map(|c| layers.feed(c)).last();
            assert_eq!(
                last.unwrap(),
                Pull {
                    received_bytes: 80,
                    parts: 2,
                    parts_done: 1,
                    percent: 86
                }
            );
        }
    }

    #[test]
    fn it_never_goes_back_and_ends_at_the_whole_image() {
        let mut layers = Layers::default();
        let mut before = 0;
        for (status, current) in [
            ("Pulling fs layer", 0),
            ("Downloading", 10),
            ("Downloading", 90),
            ("Verifying Checksum", 0),
            ("Download complete", 0),
            ("Extracting", 5),
            ("Pull complete", 0),
        ] {
            let line = serde_json::json!({ "status": status, "id": "a",
                "progressDetail": { "current": current, "total": 100 } });
            let now = layers.feed(format!("{line}\n").as_bytes()).unwrap();
            assert!(now.percent >= before, "{status}");
            before = now.percent;
        }
        assert_eq!(before, 100);
        assert_eq!(layers.now().received_bytes, 100);
    }

    #[test]
    fn an_engine_that_says_nothing_of_the_layers_gives_no_number() {
        let mut layers = Layers::default();
        assert_eq!(layers.feed(b"{\"status\":\"Trying to pull it...\"}\n"), None);
    }
}
