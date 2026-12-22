//! Usage totals. Counts and durations only; never any dictated text.

use crate::{
    config::{atomic_save, read_bounded},
    Error, Result,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

const TYPING_WORDS_PER_MINUTE: f64 = 40.0;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    pub words: u64,
    pub dictations: u64,
    pub speaking_seconds: f64,
    /// Total wait between stopping and the text being ready.
    pub wait_ms: u64,
    /// Day numbers (days since 1970, local) with at least one dictation.
    pub days: Vec<i64>,
}
impl Stats {
    pub fn load(path: &Path) -> Self {
        std::fs::File::open(path)
            .ok()
            .and_then(|f| read_bounded(f, 100_000).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        atomic_save(path, &serde_json::to_vec(self).map_err(|_| Error::Storage)?)
    }
    pub fn record(&mut self, words: u64, speaking_seconds: f64, wait_ms: u64, day: i64) {
        self.words += words;
        self.dictations += 1;
        self.speaking_seconds += speaking_seconds.max(0.0);
        self.wait_ms += wait_ms;
        if self.days.last() != Some(&day) {
            self.days.push(day);
            let excess = self.days.len().saturating_sub(400);
            self.days.drain(..excess);
        }
    }
    /// Minutes saved against typing the same words.
    pub fn minutes_saved(&self) -> f64 {
        (self.words as f64 / TYPING_WORDS_PER_MINUTE - self.speaking_seconds / 60.0).max(0.0)
    }
    pub fn average_wait_ms(&self) -> Option<u64> {
        self.wait_ms.checked_div(self.dictations)
    }
    /// Consecutive days ending today or yesterday.
    pub fn streak(&self, today: i64) -> u64 {
        let mut expected = match self.days.last() {
            Some(&d) if d == today || d == today - 1 => d,
            _ => return 0,
        };
        let mut count = 0;
        for &day in self.days.iter().rev() {
            if day != expected {
                break;
            }
            count += 1;
            expected -= 1;
        }
        count
    }
}
