//! Who speaks in a recording (ADR-0226): the voices of one part, known again in the ones that follow.
//!
//! The voice service of this server gives a print of each voice it hears in a part. Two prints that are close enough are
//! the same person: the voice keeps its number from one end of the recording to the other. A print serves only that. It
//! is forgotten when the recording is written down, and nobody is known again from one recording to another.

use serde::{Deserialize, Serialize};

/// Two prints closer than this (the cosine of their angle) are one voice. This and the next were measured on meetings
/// (ADR-0226).
const SAME: f32 = 0.55;
/// Whoever spoke for less than this in a part is given the nearest voice, and is no new one: a short print is a poor one.
const NEW: f32 = 7.0;
/// The same in the first part, where nobody is known yet: in a short recording, somebody may say only a sentence.
const FIRST: f32 = 4.0;
/// A turn shorter than this is a word said over somebody: it is not sent on its own.
const TURN: f64 = 1.0;
/// Kept around a turn, so that no word is cut.
const MARGIN: f64 = 0.25;

/// Somebody speaks between two moments of a part; `voice` is their place in [`Heard::voices`].
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Turn {
    pub from: f64,
    pub to: f64,
    pub voice: usize,
}

/// Who speaks when in a part, and the print of each voice.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Heard {
    #[serde(default)]
    pub turns: Vec<Turn>,
    #[serde(default)]
    pub voices: Vec<Vec<f32>>,
}

/// What one voice said.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Piece {
    pub from: f64,
    pub to: f64,
    pub text: String,
    pub voice: Option<usize>,
}

/// What was said in a part, with the print of each voice.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Said {
    #[serde(default)]
    pub said: Vec<Piece>,
    #[serde(default)]
    pub voices: Vec<Vec<f32>>,
}

/// A voice already heard in this recording: its number is its place, from one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Known {
    print: Vec<f32>,
    seconds: f32,
}

impl Known {
    /// The same voice again: its print is the mean of all that was heard of it.
    fn heard(&mut self, print: &[f32], seconds: f32) {
        let whole = self.seconds + seconds;
        if whole > 0.0 {
            for (old, new) in self.print.iter_mut().zip(print) {
                *old = (*old * self.seconds + new * seconds) / whole;
            }
        }
        self.seconds = whole;
    }
}

fn alike(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return -1.0;
    }
    let dot = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(x, y)| x * y).sum::<f32>();
    let size = (dot(a, a) * dot(b, b)).sqrt();
    if size > 0.0 { dot(a, b) / size } else { -1.0 }
}

/// The number of each voice of a part, from one: that of a voice heard before, or a new one, in the order in which they
/// begin to speak. `spoken` is what each says: its place in `voices`, and from when to when.
pub fn numbers(known: &mut Vec<Known>, voices: &[Vec<f32>], spoken: &[(usize, f64, f64)]) -> Vec<u16> {
    let mut seconds = vec![0.0_f32; voices.len()];
    let mut begins = vec![f64::INFINITY; voices.len()];
    for (voice, from, to) in spoken {
        if let (Some(s), Some(b)) = (seconds.get_mut(*voice), begins.get_mut(*voice)) {
            *s += (to - from) as f32;
            *b = b.min(*from);
        }
    }
    // Whoever speaks most has the surest print: they are looked at first.
    let mut order: Vec<usize> = (0..voices.len()).collect();
    order.sort_by(|a, b| seconds[*b].total_cmp(&seconds[*a]));
    let before = known.len();
    let enough = if before == 0 { FIRST } else { NEW };
    // The new voices, with when they begin.
    let mut new: Vec<(f64, Known)> = Vec::new();
    // For each voice: one of before, or one of the new ones.
    let mut of = vec![0; voices.len()];
    for i in order {
        let (print, spoke) = (&voices[i], seconds[i]);
        let near = known
            .iter()
            .chain(new.iter().map(|(_, k)| k))
            .enumerate()
            .map(|(n, k)| (n, alike(&k.print, print)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        of[i] = match near {
            Some((n, close)) if close >= SAME => {
                let k = if n < before {
                    &mut known[n]
                } else {
                    let (at, k) = &mut new[n - before];
                    *at = at.min(begins[i]);
                    k
                };
                k.heard(print, spoke);
                n
            }
            Some((n, _)) if spoke < enough => n,
            _ => {
                let voice = Known {
                    print: print.clone(),
                    seconds: spoke,
                };
                new.push((begins[i], voice));
                before + new.len() - 1
            }
        };
    }
    let mut turn: Vec<usize> = (0..new.len()).collect();
    turn.sort_by(|a, b| new[*a].0.total_cmp(&new[*b].0));
    for n in &turn {
        known.push(new[*n].1.clone());
    }
    let number = |n: usize| match n.checked_sub(before) {
        Some(new) => before + turn.iter().position(|t| *t == new).unwrap_or_default(),
        None => n,
    };
    of.into_iter()
        .map(|n| u16::try_from(number(n) + 1).unwrap_or(u16::MAX))
        .collect()
}

/// A part cut where another voice begins, for words that are written down elsewhere: nothing twice, and nothing too short to
/// have a word in it.
pub fn speeches(turns: &[Turn], numbers: &[u16], seconds: f64) -> Vec<(f64, f64, u16)> {
    let mut sorted: Vec<&Turn> = turns.iter().collect();
    sorted.sort_by(|a, b| a.from.total_cmp(&b.from));
    let mut out: Vec<(f64, f64, u16)> = Vec::new();
    for t in sorted {
        let Some(&voice) = numbers.get(t.voice) else {
            continue;
        };
        match out.last_mut() {
            Some(last) if last.2 == voice => last.1 = last.1.max(t.to),
            last => {
                let from = last.map_or(t.from, |l| t.from.max(l.1));
                if t.to - from >= TURN {
                    out.push((from, t.to, voice));
                }
            }
        }
    }
    let ends: Vec<f64> = out.iter().map(|s| s.1).collect();
    let starts: Vec<f64> = out.iter().map(|s| s.0).collect();
    for (i, s) in out.iter_mut().enumerate() {
        let before = if i == 0 {
            0.0
        } else {
            f64::midpoint(ends[i - 1], s.0)
        };
        let after = starts.get(i + 1).map_or(seconds, |t| f64::midpoint(s.1, *t));
        s.0 = (s.0 - MARGIN).max(before);
        s.1 = (s.1 + MARGIN).min(after);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADA: [f32; 3] = [1.0, 0.1, 0.0];
    const BOB: [f32; 3] = [0.0, 1.0, 0.1];

    #[test]
    fn a_voice_keeps_its_number_from_part_to_part() {
        let mut known = Vec::new();
        // The first to speak is the first voice, whoever speaks most.
        let two = [(0, 3.0, 23.0), (1, 0.0, 5.0)];
        assert_eq!(numbers(&mut known, &[BOB.to_vec(), ADA.to_vec()], &two), [2, 1]);
        // The other way round in the next part, and a little different.
        let two = [(0, 0.0, 9.0), (1, 9.0, 17.0)];
        let voices = [vec![0.1, 0.9, 0.0], vec![0.9, 0.0, 0.1]];
        assert_eq!(numbers(&mut known, &voices, &two), [2, 1]);
        assert_eq!(known.len(), 2);
        assert!((known[1].seconds - 29.0).abs() < 1e-3);
        // Somebody else comes in.
        assert_eq!(numbers(&mut known, &[vec![0.0, 0.0, 1.0]], &[(0, 1.0, 9.0)]), [3]);
    }

    #[test]
    fn a_word_or_two_make_no_new_voice() {
        let mut known = Vec::new();
        let two = [(0, 0.0, 20.0), (1, 20.0, 40.0)];
        numbers(&mut known, &[ADA.to_vec(), BOB.to_vec()], &two);
        assert_eq!(numbers(&mut known, &[vec![0.3, 0.4, 1.0]], &[(0, 2.0, 2.8)]), [2]);
        assert_eq!(known.len(), 2);
        // A sentence makes a voice in the first part, and not later.
        let five = [(0, 0.0, 20.0), (1, 20.0, 25.0)];
        let mut short = Vec::new();
        assert_eq!(numbers(&mut short, &[ADA.to_vec(), BOB.to_vec()], &five), [1, 2]);
        assert_eq!(numbers(&mut short, &[vec![0.0, 0.0, 1.0]], &[(0, 0.0, 5.0)]), [2]);
        // Nothing to compare with.
        assert_eq!(numbers(&mut Vec::new(), &[ADA.to_vec()], &[(0, 0.0, 0.5)]), [1]);
        assert_eq!(numbers(&mut known, &[], &[(3, 0.0, 1.0)]), Vec::<u16>::new());
    }

    #[test]
    fn a_part_is_cut_where_another_voice_begins() {
        let t = |from, to, voice| Turn { from, to, voice };
        let turns = [
            t(0.5, 4.0, 0),
            t(4.2, 6.0, 0),
            // A word over the other one.
            t(5.0, 5.6, 1),
            t(6.4, 12.0, 1),
            t(12.0, 12.4, 0),
            t(13.0, 20.0, 1),
        ];
        let cut = speeches(&turns, &[1, 2], 20.1);
        assert_eq!(cut.len(), 2, "{cut:?}");
        assert_eq!((cut[0].2, cut[1].2), (1, 2));
        assert!(
            (cut[0].0 - 0.25).abs() < 1e-9 && (cut[0].1 - 6.2).abs() < 1e-9,
            "{cut:?}"
        );
        assert!(
            (cut[1].0 - 6.2).abs() < 1e-9 && (cut[1].1 - 20.1).abs() < 1e-9,
            "{cut:?}"
        );
        assert!(speeches(&[], &[], 10.0).is_empty());
    }
}
