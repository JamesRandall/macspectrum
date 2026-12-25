//! The last minute: snapshots that share the memory that didn't change,
//! and the keys pressed between them. The machine is deterministic,
//! so replaying from a snapshot reaches any instruction exactly.

use crate::computer::{Computer, Input, Parts, Printer};
use std::collections::VecDeque;
use std::sync::Arc;

const PAGE: usize = 4096;

pub struct Snapshot {
    pub at: u64,
    pages: Vec<Arc<[u8]>>,
    parts: Parts,
    /// A small picture: 96 x 72, RGBA.
    pub thumbnail: Vec<u32>,
}

/// Which keys are down, as the host set them, and when.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Moment {
    at: u64,
    input: Input,
}

pub struct Rewinder {
    pub snapshots: VecDeque<Snapshot>,
    inputs: VecDeque<Moment>,
    /// Seconds between snapshots.
    pub interval: f64,
    pub keep: usize,
    pub enabled: bool,
}

impl Default for Rewinder {
    fn default() -> Self {
        Rewinder { snapshots: VecDeque::new(), inputs: VecDeque::new(), interval: 0.5, keep: 120, enabled: true }
    }
}

pub const THUMB: (usize, usize) = (96, 72);

impl Rewinder {
    pub fn reset(&mut self) {
        self.snapshots.clear();
        self.inputs.clear();
    }

    pub fn capture_if_due(&mut self, c: &mut dyn Computer) {
        let due = self.snapshots.back().is_none_or(|s| c.now() >= s.at + (self.interval * c.hz() as f64) as u64);
        if self.enabled && due {
            self.capture(c);
        }
    }

    /// Takes a snapshot now: also needed after anything from outside that isn't an input.
    pub fn capture(&mut self, c: &mut dyn Computer) {
        if !self.enabled {
            return;
        }
        let state = c.save_state();
        let last = self.snapshots.back();
        let pages = state
            .chunks(PAGE)
            .enumerate()
            .map(|(i, p)| match last.and_then(|l| l.pages.get(i)) {
                Some(old) if **old == *p => old.clone(),
                _ => p.into(),
            })
            .collect();
        let (w, h) = THUMB;
        let p = c.picture();
        let thumbnail = (0..w * h).map(|i| p.pixels[i / w * p.height / h * p.width + i % w * p.width / w]).collect();
        self.snapshots.push_back(Snapshot { at: c.now(), pages, parts: c.parts(), thumbnail });
        while self.snapshots.len() > self.keep {
            self.snapshots.pop_front();
            let first = self.snapshots[0].at;
            while self.inputs.front().is_some_and(|i| i.at < first) {
                self.inputs.pop_front();
            }
        }
    }

    /// Sets the keys, remembering when.
    pub fn input(&mut self, c: &mut dyn Computer, input: Input) {
        if c.input() == input {
            return;
        }
        c.set_input(input);
        if self.enabled {
            self.inputs.push_back(Moment { at: c.now(), input });
        }
    }

    /// The oldest moment there is to go back to.
    pub fn oldest(&self) -> Option<u64> {
        self.snapshots.front().map(|s| s.at)
    }

    fn restore(&self, c: &mut dyn Computer, i: usize) {
        let s = &self.snapshots[i];
        let bytes: Vec<u8> = s.pages.iter().flat_map(|p| p.iter().copied()).collect();
        c.set_parts(&s.parts);
        let _ = c.load_state(&bytes);
    }

    /// The snapshot to start from to be somewhere before `at`.
    pub fn before(&self, at: u64) -> Option<usize> {
        self.snapshots.iter().rposition(|s| s.at < at)
    }

    /// Restores a snapshot and replays from it, an instruction at a time,
    /// until `done` says so (it's asked before each).
    pub fn replay(&self, c: &mut dyn Computer, from: usize, mut done: impl FnMut(&mut dyn Computer) -> bool) {
        self.restore(c, from);
        let start = self.snapshots[from].at;
        let mut inputs = self.inputs.iter().filter(|i| i.at >= start).peekable();
        // (What's printed was printed the first time.)
        let printer: Printer = std::mem::take(c.printer());
        loop {
            while let Some(i) = inputs.next_if(|i| i.at <= c.now()) {
                c.set_input(i.input);
            }
            if done(c) {
                break;
            }
            c.step();
        }
        *c.printer() = printer;
        c.sound().output.clear();
        c.picture_mut().ready = false;
    }

    /// Goes to a moment in the past, exactly. What came after stays until
    /// the machine runs on: see `truncate`.
    pub fn go_to(&self, c: &mut dyn Computer, at: u64) -> bool {
        match self.snapshots.iter().rposition(|s| s.at <= at) {
            Some(i) => {
                self.replay(c, i, |c| c.now() >= at);
                true
            }
            None => false,
        }
    }

    /// Forgets what was to come: the past has changed.
    pub fn truncate(&mut self, now: u64) {
        while self.snapshots.back().is_some_and(|s| s.at > now) {
            self.snapshots.pop_back();
        }
        while self.inputs.back().is_some_and(|i| i.at > now) {
            self.inputs.pop_back();
        }
    }

    /// Memory used, counting shared pages once.
    pub fn bytes(&self) -> usize {
        let mut seen = std::collections::HashSet::new();
        self.snapshots.iter().flat_map(|s| &s.pages).filter(|p| seen.insert(p.as_ptr())).map(|p| p.len()).sum()
    }
}
