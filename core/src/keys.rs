//! The keyboards: each key as the row it's in (high digit) and the bit (low),
//! or several at once, for the keys later models have that press two of the first one's.

use crate::computer::{Family, Model};

pub type Key = (&'static str, &'static [u8]);

const CAPS: u8 = 0x00;
const SYMBOL: u8 = 0x71;

const SPECTRUM: [Key; 67] = [
    ("caps shift", &[CAPS]), ("z", &[0x01]), ("x", &[0x02]), ("c", &[0x03]), ("v", &[0x04]),
    ("a", &[0x10]), ("s", &[0x11]), ("d", &[0x12]), ("f", &[0x13]), ("g", &[0x14]),
    ("q", &[0x20]), ("w", &[0x21]), ("e", &[0x22]), ("r", &[0x23]), ("t", &[0x24]),
    ("1", &[0x30]), ("2", &[0x31]), ("3", &[0x32]), ("4", &[0x33]), ("5", &[0x34]),
    ("0", &[0x40]), ("9", &[0x41]), ("8", &[0x42]), ("7", &[0x43]), ("6", &[0x44]),
    ("p", &[0x50]), ("o", &[0x51]), ("i", &[0x52]), ("u", &[0x53]), ("y", &[0x54]),
    ("enter", &[0x60]), ("l", &[0x61]), ("k", &[0x62]), ("j", &[0x63]), ("h", &[0x64]),
    ("space", &[0x70]), ("symbol shift", &[SYMBOL]), ("m", &[0x72]), ("n", &[0x73]), ("b", &[0x74]),
    // The Spectrum+'s, which press two.
    ("delete", &[CAPS, 0x40]), ("break", &[CAPS, 0x70]), ("edit", &[CAPS, 0x30]), ("caps lock", &[CAPS, 0x31]), ("true video", &[CAPS, 0x32]), ("inverse video", &[CAPS, 0x33]),
    ("left", &[CAPS, 0x34]), ("down", &[CAPS, 0x44]), ("up", &[CAPS, 0x43]), ("right", &[CAPS, 0x42]), ("graphics", &[CAPS, 0x41]), ("extend mode", &[CAPS, SYMBOL]),
    (",", &[SYMBOL, 0x73]), (".", &[SYMBOL, 0x72]), (";", &[SYMBOL, 0x51]),
    ("joy up", &[0x80]), ("joy down", &[0x81]), ("joy left", &[0x82]), ("joy right", &[0x83]), ("joy fire", &[0x84]), ("joy fire 2", &[0x85]),
    ("joy2 up", &[0x90]), ("joy2 down", &[0x91]), ("joy2 left", &[0x92]), ("joy2 right", &[0x93]), ("joy2 fire", &[0x94]), ("joy2 fire 2", &[0x95]),
];

const ZX81: [Key; 47] = [
    ("shift", &[0x00]), ("z", &[0x01]), ("x", &[0x02]), ("c", &[0x03]), ("v", &[0x04]),
    ("a", &[0x10]), ("s", &[0x11]), ("d", &[0x12]), ("f", &[0x13]), ("g", &[0x14]),
    ("q", &[0x20]), ("w", &[0x21]), ("e", &[0x22]), ("r", &[0x23]), ("t", &[0x24]),
    ("1", &[0x30]), ("2", &[0x31]), ("3", &[0x32]), ("4", &[0x33]), ("5", &[0x34]),
    ("0", &[0x40]), ("9", &[0x41]), ("8", &[0x42]), ("7", &[0x43]), ("6", &[0x44]),
    ("p", &[0x50]), ("o", &[0x51]), ("i", &[0x52]), ("u", &[0x53]), ("y", &[0x54]),
    ("enter", &[0x60]), ("l", &[0x61]), ("k", &[0x62]), ("j", &[0x63]), ("h", &[0x64]),
    ("space", &[0x70]), (".", &[0x71]), ("m", &[0x72]), ("n", &[0x73]), ("b", &[0x74]),
    ("delete", &[0x00, 0x40]), ("edit", &[0x00, 0x30]), ("left", &[0x00, 0x34]), ("down", &[0x00, 0x44]), ("up", &[0x00, 0x43]), ("right", &[0x00, 0x42]), ("graphics", &[0x00, 0x41]),
];

/// As KEYROW has them.
const QL: [Key; 76] = [
    ("f4", &[0x00]), ("f1", &[0x01]), ("5", &[0x02]), ("f2", &[0x03]), ("f3", &[0x04]), ("f5", &[0x05]), ("4", &[0x06]), ("7", &[0x07]),
    ("enter", &[0x10]), ("left", &[0x11]), ("up", &[0x12]), ("esc", &[0x13]), ("right", &[0x14]), ("\\", &[0x15]), ("space", &[0x16]), ("down", &[0x17]),
    ("]", &[0x20]), ("z", &[0x21]), (".", &[0x22]), ("c", &[0x23]), ("b", &[0x24]), ("£", &[0x25]), ("m", &[0x26]), ("'", &[0x27]),
    ("[", &[0x30]), ("caps lock", &[0x31]), ("k", &[0x32]), ("s", &[0x33]), ("f", &[0x34]), ("=", &[0x35]), ("g", &[0x36]), (";", &[0x37]),
    ("l", &[0x40]), ("3", &[0x41]), ("h", &[0x42]), ("1", &[0x43]), ("a", &[0x44]), ("p", &[0x45]), ("d", &[0x46]), ("j", &[0x47]),
    ("9", &[0x50]), ("w", &[0x51]), ("i", &[0x52]), ("tab", &[0x53]), ("r", &[0x54]), ("-", &[0x55]), ("y", &[0x56]), ("o", &[0x57]),
    ("8", &[0x60]), ("2", &[0x61]), ("6", &[0x62]), ("q", &[0x63]), ("e", &[0x64]), ("0", &[0x65]), ("t", &[0x66]), ("u", &[0x67]),
    ("shift", &[0x70]), ("control", &[0x71]), ("alt", &[0x72]), ("x", &[0x73]), ("v", &[0x74]), ("/", &[0x75]), ("n", &[0x76]), (",", &[0x77]),
    ("joy up", &[0x80]), ("joy down", &[0x81]), ("joy left", &[0x82]), ("joy right", &[0x83]), ("joy fire", &[0x84]),
    ("joy2 up", &[0x90]), ("joy2 down", &[0x91]), ("joy2 left", &[0x92]), ("joy2 right", &[0x93]), ("joy2 fire", &[0x94]),
    ("delete", &[0x71, 0x11]), ("break", &[0x71, 0x16]),
];

pub fn keys(f: Family) -> &'static [Key] {
    match f {
        Family::Spectrum => &SPECTRUM,
        Family::Zx81 => &ZX81,
        Family::Ql => &QL,
    }
}

/// A key's codes by its name, forgivingly.
pub fn named(f: Family, n: &str) -> Option<&'static [u8]> {
    let l = n.trim().to_lowercase();
    let l = match l.as_str() {
        "" if n == " " => "space",
        "spacebar" => "space",
        "\n" | "return" | "newline" => "enter",
        "escape" => "esc",
        "ctrl" => "control",
        "backspace" | "rubout" => "delete",
        "caps" if f == Family::Spectrum => "caps shift",
        "shift" if f == Family::Spectrum => "caps shift",
        "caps shift" if f != Family::Spectrum => "shift",
        "symbol" | "sym" => "symbol shift",
        "fire" | "joy fire 1" | "joy fire1" => "joy fire",
        "extended mode" => "extend mode",
        s => s,
    };
    keys(f).iter().find(|k| k.0 == l).map(|k| k.1)
}

/// The keys that together type a character, where one press does. Capitals are typed with a shift.
pub fn for_character(f: Family, c: char) -> Option<Vec<u8>> {
    let one = |n: &str| named(f, n).map(|k| k.to_vec());
    let with = |shift: &str, n: &str| Some([named(f, shift)?, named(f, n)?].concat());
    match c {
        '\n' | '\r' => return one("enter"),
        ' ' => return one("space"),
        '\u{8}' | '\u{7F}' => return one("delete"),
        '\u{1B}' if f == Family::Ql => return one("esc"),
        '\t' if f == Family::Ql => return one("tab"),
        '0'..='9' => return one(&c.to_string()),
        'a'..='z' => return one(&c.to_string()),
        // (The ZX81 has only capitals, which its shift isn't for.)
        'A'..='Z' if f == Family::Zx81 => return one(&c.to_string()),
        'A'..='Z' => return with("shift", &c.to_string()),
        _ => {}
    }
    let list: &[(char, &str)] = match f {
        Family::Spectrum => &[
            ('!', "1"), ('@', "2"), ('#', "3"), ('$', "4"), ('%', "5"), ('&', "6"), ('\'', "7"), ('(', "8"), (')', "9"), ('_', "0"), ('<', "r"), ('>', "t"), (';', "o"), ('"', "p"),
            ('-', "j"), ('+', "k"), ('=', "l"), (':', "z"), ('£', "x"), ('?', "c"), ('/', "v"), ('*', "b"), (',', "n"), ('.', "m"), ('^', "h"), ('↑', "h"),
        ],
        Family::Zx81 => &[
            ('$', "u"), ('(', "i"), (')', "o"), ('"', "p"), ('-', "j"), ('+', "k"), ('=', "l"), (':', "z"), (';', "x"), ('?', "c"), ('/', "v"), ('*', "b"), ('<', "n"), ('>', "m"), (',', "."), ('£', "space"),
        ],
        Family::Ql => &[
            ('!', "1"), ('@', "2"), ('#', "3"), ('$', "4"), ('%', "5"), ('^', "6"), ('&', "7"), ('*', "8"), ('(', "9"), (')', "0"), ('_', "-"), ('+', "="), ('{', "["), ('}', "]"),
            (':', ";"), ('"', "'"), ('<', ","), ('>', "."), ('?', "/"), ('|', "\\"), ('~', "£"),
        ],
    };
    if let Some((_, k)) = list.iter().find(|l| l.0 == c) {
        return with(if f == Family::Spectrum { "symbol shift" } else { "shift" }, k);
    }
    keys(f).iter().find(|k| k.0.chars().eq([c]) && k.1.len() == 1).map(|k| k.1.to_vec())
}

/// Types at a keyboard that's looked at 50 times a second: call `next` that often.
#[derive(Clone, Default)]
pub struct Typist {
    queue: std::collections::VecDeque<Press>,
    /// The keys it has down.
    pub rows: [u8; 10],
    wait: u8,
    now: Press,
    last: Press,
    /// For a keyboard that's read every frame with no more waiting than the Spectrum's ROM needs.
    pub quick: bool,
}
/// Up to four keys at once, a code each and 0xFF for none; or a wait.
#[derive(Clone, Copy, PartialEq, Default)]
pub struct Press {
    keys: [u8; 4],
    frames: u8,
}
crate::sync_fields!(Press { keys, frames });
crate::sync_fields!(TypistState { rows, wait, now, last });
struct TypistState {
    rows: [u8; 10],
    wait: u8,
    now: Press,
    last: Press,
}
impl crate::state::Sync for Typist {
    fn sync(&mut self, s: &mut crate::state::State) {
        s.deque(&mut self.queue, 1 << 20);
        let mut t = TypistState { rows: self.rows, wait: self.wait, now: self.now, last: self.last };
        t.sync(s);
        (self.rows, self.wait, self.now, self.last) = (t.rows, t.wait, t.now, t.last);
    }
}
impl Typist {
    pub fn quick() -> Typist {
        Typist { quick: true, ..Typist::default() }
    }
    /// Keys pressed together, the shifts first.
    pub fn press(&mut self, codes: &[u8]) {
        let mut keys = [0xFF; 4];
        for (k, c) in keys.iter_mut().zip(codes) {
            *k = *c;
        }
        self.queue.push_back(Press { keys, frames: 0 });
    }
    pub fn pause(&mut self, frames: u8) {
        self.queue.push_back(Press { keys: [0xFF; 4], frames });
    }
    pub fn busy(&self) -> bool {
        !self.queue.is_empty() || self.wait > 0
    }
    pub fn stop(&mut self) {
        *self = Typist { quick: self.quick, ..Typist::default() };
    }
    /// Between keys: the next call would start another.
    pub fn between(&self) -> bool {
        self.wait == 0
    }
    /// A frame goes by. Shifts go down before their key and up after it, or it could be looked at in between.
    pub fn next(&mut self) {
        if self.wait == 0 {
            let Some(p) = self.queue.pop_front() else { return };
            self.now = p;
            // (A key that's pressed twice has to be seen to come up.)
            self.wait = if p.frames > 0 { p.frames } else if p.keys[0] == self.last.keys[0] || p.keys[1] != 0xFF || self.last.keys[1] != 0xFF { 9 } else { 7 };
            if self.quick && p.frames == 0 {
                let main = |p: &Press| p.keys.iter().rfind(|k| **k != 0xFF).copied();
                // (The ROM forgets a key after five frames, and it has to before it's pressed again.)
                self.wait = if main(&p) == main(&self.last) { 11 } else { 6 };
            }
            self.last = p;
        }
        self.wait -= 1;
        self.rows = [0; 10];
        if self.now.frames > 0 {
            return;
        }
        let n = self.now.keys.iter().take_while(|k| **k != 0xFF).count();
        let down = match self.wait {
            _ if self.quick => match self.wait {
                4 => n.saturating_sub(1),
                2 | 3 => n,
                1 => n.saturating_sub(1),
                _ => 0,
            },
            6.. => 0,
            5 => n.saturating_sub(1),
            2..=4 => n,
            1 => n.saturating_sub(1),
            _ => 0,
        };
        for k in &self.now.keys[..down] {
            self.rows[*k as usize >> 4] |= 1 << (k & 7);
        }
    }
}

/// Whether a model's keyboard has moving keys and the rest of the Spectrum+'s.
pub fn has_plus_keys(m: Model) -> bool {
    !matches!(m, Model::Spectrum16 | Model::Spectrum48) && m.info().family == Family::Spectrum
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_printable_character_the_ql_has_can_be_typed() {
        for c in (32..127u8).map(char::from).filter(|c| *c != '`') {
            assert!(for_character(Family::Ql, c).is_some(), "{c}");
        }
    }
    #[test]
    fn no_two_keys_are_the_same() {
        for f in [Family::Spectrum, Family::Zx81, Family::Ql] {
            let mut l: Vec<_> = keys(f).iter().map(|k| k.1).collect();
            l.sort();
            l.dedup();
            assert_eq!(l.len(), keys(f).len());
        }
    }
}
