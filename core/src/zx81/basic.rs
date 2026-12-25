//! Sinclair's first two BASICs: their characters, words, programs and variables, read out of whichever ROM's fitted.

use super::bus::Bus;
use super::typing::SHIFTED;
use crate::computer::{BasicLine, Variable};
use std::collections::HashMap;

/// Where things are in the ROM, or 0 if it has nothing like them.
#[derive(Clone, Copy, Default)]
pub struct Places {
    /// LOAD's about to listen for a program, and where it goes when it's got one.
    pub load: u16,
    pub loaded: u16,
    pub save: u16,
    /// Saving's over, however it went.
    pub done: u16,
    /// The editor starts waiting for a key, and has one. The ZX80 has two places.
    pub wait: [u16; 2],
    pub key: [u16; 2],
    /// A statement's about to run, and the program's ended.
    pub statement: u16,
    /// Between one and the next.
    pub between: u16,
    pub ended: u16,
    /// The ZX81 has an error in L, on its way to ERR_NR. The ZX80, which uses them for its own purposes too, is about to report the one that's there.
    pub error: u16,
    /// Starts BASIC off again with whatever program's there.
    pub restart: u16,
}

pub struct Basic {
    pub zx80: bool,
    pub at: Places,
    /// The names of codes from $40.
    names: Vec<Option<String>>,
    characters: [char; 64],
    codes: HashMap<char, u8>,
    /// Words to look for, the longest first.
    commands: Vec<(Vec<char>, u8)>,
    words: Vec<(Vec<char>, u8)>,
    /// Which key and shift each code's on; and on the ZX81, which key after SHIFT and ENTER, or in graphics.
    keys: HashMap<u8, u16>,
    functions: HashMap<u8, u16>,
    graphics: HashMap<u8, u16>,
    symbols: Vec<(u32, String)>,
}

const ZX81: &str = "\"£$:?()><=+-*/;,.0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const ZX80: &str = "£$:?()-+*/=><;,.0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const BLOCKS: [char; 16] = [' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█'];
const NUMBER: u8 = 0x7E;
pub const PROGRAM: [u16; 2] = [0x407D, 0x4028];

/// A character's pattern as a character: quarters, or grey.
fn block(p: &[u8]) -> char {
    let solid = |b: u8| matches!(b, 0 | 0xF0 | 0x0F | 0xFF);
    if p.iter().all(|b| solid(*b)) {
        let q = |r: usize, m: u8| (p[r] & m != 0) as usize;
        return BLOCKS[q(0, 0xF0) | q(0, 0x0F) << 1 | q(7, 0xF0) << 2 | q(7, 0x0F) << 3];
    }
    match (solid(p[0]), solid(p[7])) {
        (true, _) => '🮏',
        (_, true) => '🮎',
        _ => '▒',
    }
}

/// Where a place in the ROM this was written for is in another edition: the same code, not far away.
fn adapt(rom: &[u8], known: &[u8], a: u16) -> u16 {
    let a = a as usize;
    if rom == known || rom.len() != known.len() {
        return if rom.len() == known.len() { a as u16 } else { 0 };
    }
    let n = 14.min(known.len() - a);
    let like = |at: usize| (0..n).filter(|i| rom.get(at + i) == Some(&known[a + i])).count();
    let best = (0..=40usize).map(|d| if d % 2 == 0 { a + d / 2 } else { a.saturating_sub(d / 2 + 1) }).max_by_key(|at| (like(*at), std::cmp::Reverse(at.abs_diff(a)))).unwrap();
    if like(best) * 3 >= n * 2 { best as u16 } else { 0 }
}

impl Basic {
    pub fn new(rom: &[u8], known: &[u8]) -> Basic {
        let zx80 = rom.len() == 0x1000;
        let set = &rom[rom.len() - 512..];
        let text: Vec<char> = if zx80 { ZX80 } else { ZX81 }.chars().collect();
        let mut characters = [' '; 64];
        characters[64 - text.len()..].copy_from_slice(&text);
        for c in 1..64 - text.len() {
            characters[c] = block(&set[c * 8..c * 8 + 8]);
        }
        if zx80 {
            characters[1] = '"';
        }
        let mut codes: HashMap<char, u8> = HashMap::new();
        for (i, c) in characters.iter().enumerate() {
            codes.entry(*c).or_insert(i as u8);
        }
        for i in 0..64 - text.len() {
            if let Some(n) = BLOCKS.iter().position(|b| *b == characters[i]) {
                codes.entry(BLOCKS[15 - n]).or_insert(0x80 | i as u8);
            }
        }

        // The words: each ends with its top bit set. The first's for what isn't one.
        let mut names = vec![None; 192];
        let (mut at, first) = if zx80 { (0xBB, 0xD4) } else { (0x111, 0xC0) };
        let mut word = || {
            let mut w = String::new();
            loop {
                let b = rom[at];
                at += 1;
                w.push(characters[b as usize & 63]);
                if b & 0x80 != 0 {
                    return Some(w).filter(|w| w != "?");
                }
            }
        };
        word();
        for c in first..=255 {
            names[c - 64] = word();
        }
        if !zx80 {
            for c in 0..3 {
                names[c] = word();
            }
        }
        let (mut commands, mut words) = (vec![], vec![]);
        for (i, n) in names.iter().enumerate() {
            let (c, Some(n)) = (i as u8 + 64, n) else { continue };
            // (A quote's a character however it's kept.)
            if n.contains('"') {
                continue;
            }
            let l = if c >= if zx80 { 0xE6 } else { 0xE1 } { &mut commands } else { &mut words };
            l.push((n.chars().collect::<Vec<char>>(), c));
            let other: &[&str] = match n.as_str() {
                "GOTO" => &["GO TO"],
                "GOSUB" => &["GO SUB"],
                "GO TO" => &["GOTO"],
                "GO SUB" => &["GOSUB"],
                "CONT" => &["CONTINUE"],
                "RAND" => &["RANDOMISE", "RANDOMIZE"],
                "RANDOMISE" => &["RANDOMIZE"],
                _ => &[],
            };
            l.extend(other.iter().map(|w| (w.chars().collect(), c)));
        }
        commands.sort_by_key(|w| std::cmp::Reverse(w.0.len()));
        words.sort_by_key(|w| std::cmp::Reverse(w.0.len()));

        // The keyboard's tables go from Z along each half row.
        let key = |i: usize| if i < 4 { i as u16 + 1 } else { ((i - 4) / 5 + 1 << 4 | (i - 4) % 5) as u16 };
        let (mut keys, mut functions, mut graphics) = (HashMap::new(), HashMap::new(), HashMap::new());
        let unshifted = if zx80 { 0x6C } else { 0x7E };
        for i in 0..39 {
            keys.entry(rom[unshifted + i]).or_insert(key(i));
        }
        for i in 0..39 {
            keys.entry(rom[unshifted + 39 + i]).or_insert(key(i) | SHIFTED);
        }
        if !zx80 {
            for i in 0..39 {
                functions.entry(rom[0xCC + i]).or_insert(key(i));
                if i >= 4 && 0xEF + i < 0x111 {
                    graphics.entry(rom[0xEF + i]).or_insert(key(i) | SHIFTED);
                }
            }
        }
        let places = if zx80 {
            Places { load: 0x207, loaded: 0x283, save: 0x1B7, done: 0x283, wait: [0x320, 0x4B4], key: [0x323, 0x4B7], statement: 0x444, between: 0x444, ended: 0x488, error: 0x488, restart: 0x283 }
        } else {
            Places { load: 0x347, loaded: 0x207, save: 0x2FC, done: 0x207, wait: [0x4CA, 0], key: [0x4D3, 0], statement: 0xCC1, between: 0x676, ended: 0x6AE, error: 0x58, restart: 0x413 }
        };
        let f = |a: u16| if a == 0 { 0 } else { adapt(rom, known, a) };
        let at = Places {
            load: f(places.load), loaded: f(places.loaded), save: f(places.save), done: f(places.done), wait: places.wait.map(f), key: places.key.map(f),
            statement: f(places.statement), between: f(places.between), ended: f(places.ended), error: f(places.error), restart: f(places.restart),
        };
        let mut symbols: Vec<(u32, String)> = vec![];
        for l in if zx80 { ROUTINES_80 } else { ROUTINES_81 }.split_whitespace() {
            let (a, n) = l.split_once('=').unwrap();
            let a = f(u16::from_str_radix(a, 16).unwrap());
            if a > 0 || n == "START" {
                symbols.push((a as u32, n.into()));
            }
        }
        for l in if zx80 { VARIABLES_80 } else { VARIABLES_81 }.split_whitespace() {
            let (a, n) = l.split_once('=').unwrap();
            symbols.push((u32::from_str_radix(a, 16).unwrap(), n.into()));
        }
        Basic { zx80, at, names, characters, codes, commands, words, keys, functions, graphics, symbols }
    }
    pub fn symbols(&self) -> Vec<(u32, String)> {
        self.symbols.clone()
    }

    // MARK: Characters

    /// A character on the screen: inverse ones look like themselves.
    pub fn character(&self, c: u8) -> char {
        let k = self.characters[c as usize & 63];
        match BLOCKS.iter().position(|b| *b == k) {
            Some(n) if c & 0x80 != 0 && n > 0 => BLOCKS[15 - n],
            _ => k,
        }
    }
    /// The same in a listing, where %A is an inverse A.
    fn listed(&self, c: u8) -> Option<String> {
        if c & 0x40 != 0 {
            return None;
        }
        let k = self.characters[c as usize & 63];
        Some(match BLOCKS.iter().position(|b| *b == k) {
            _ if c & 0x80 == 0 => k.into(),
            Some(n) => BLOCKS[15 - n].into(),
            None => format!("%{k}"),
        })
    }
    pub fn name(&self, c: u8) -> Option<&str> {
        self.names.get((c as usize).checked_sub(64)?)?.as_deref()
    }
    fn code(&self, c: char) -> Option<u8> {
        self.codes.get(&match c {
            '“' | '”' => '"',
            '–' | '—' => '-',
            c => c.to_ascii_uppercase(),
        }).copied()
    }
    /// Characters as they are, with the ZX80's own codes for its signs.
    pub fn plain(&self, t: &str) -> Vec<u8> {
        let s: Vec<char> = t.chars().collect();
        let (mut i, mut out) = (0, vec![]);
        while i < s.len() {
            i += self.one(&s[i..], &mut out).max(1);
        }
        out
    }
    /// One character, or something standing for some. How much of the text it was.
    fn one(&self, s: &[char], out: &mut Vec<u8>) -> usize {
        if s.starts_with(&['\\', '{']) {
            if let Some(n) = s.iter().position(|c| *c == '}') {
                let h: String = s[2..n].iter().collect();
                if let Some(b) = crate::session::unhex(&h) {
                    out.extend(b);
                    return n + 1;
                }
            }
        }
        if let ['%', c, ..] = s {
            if let Some(c) = self.code(*c) {
                out.push(c | 0x80);
                return 2;
            }
        }
        if self.zx80 {
            if let Some((w, c)) = self.words.iter().find(|(w, _)| w.len() == 1 && w[0] == s[0]) {
                out.push(*c);
                return w.len();
            }
        }
        // (What there's no such character for is left out.)
        out.extend(self.code(s[0]));
        1
    }

    // MARK: Text to BASIC

    /// Makes text what the ROM would have kept: `statement` if it can start with a command, and `numbers` with their values after them.
    pub fn tokenise(&self, t: &str, statement: bool, numbers: bool) -> Result<Vec<u8>, String> {
        let s: Vec<char> = t.chars().map(|c| c.to_ascii_uppercase()).collect();
        let (mut i, mut out, mut command) = (0, vec![], statement);
        while i < s.len() {
            let c = s[i];
            if c == ' ' {
                i += 1;
            } else if command && c.is_ascii_digit() && out.iter().all(|c| (0x1C..0x26).contains(c)) {
                // The line's number.
                out.push(self.code(c).unwrap());
                i += 1;
            } else if command {
                let word = self.commands.iter().find(|(w, _)| s[i..].starts_with(w) && !s.get(i + w.len()).is_some_and(|c| c.is_ascii_alphabetic()));
                let Some((w, code)) = word else {
                    let w: String = s[i..].iter().take_while(|c| **c != ' ').collect();
                    return Err(format!("“{w}” isn’t a command the {} knows.", if self.zx80 { "ZX80" } else { "ZX81" }));
                };
                out.push(*code);
                i += w.len();
                command = false;
                if self.name(*code) == Some("REM") {
                    i += (s.get(i) == Some(&' ')) as usize;
                    out.extend(self.plain(&s[i..].iter().collect::<String>()));
                    break;
                }
            } else if c == '"' || c == '“' {
                let quote = self.code('"').unwrap();
                out.push(quote);
                i += 1;
                let from = i;
                while i < s.len() {
                    if matches!(s[i], '"' | '”') {
                        // Two are the ZX81's picture of a quote, unless they're all there is.
                        if !self.zx80 && s.get(i + 1) == Some(&'"') && (i > from || s.get(i + 2) == Some(&'"')) {
                            out.push(0xC0);
                            i += 2;
                            continue;
                        }
                        out.push(quote);
                        i += 1;
                        break;
                    }
                    i += self.one(&s[i..], &mut out);
                }
            } else if c.is_ascii_digit() || c == '.' && s.get(i + 1).is_some_and(|c| c.is_ascii_digit()) {
                let from = i;
                let digits = |i: &mut usize| while s.get(*i).is_some_and(|c| c.is_ascii_digit()) { *i += 1 };
                digits(&mut i);
                if !self.zx80 {
                    if s.get(i) == Some(&'.') {
                        i += 1;
                        digits(&mut i);
                    }
                    let signed = matches!(s.get(i + 1), Some('+' | '-')) as usize;
                    if s.get(i) == Some(&'E') && s.get(i + 1 + signed).is_some_and(|c| c.is_ascii_digit()) {
                        i += 1 + signed;
                        digits(&mut i);
                    }
                }
                let n: String = s[from..i].iter().collect();
                out.extend(n.chars().filter_map(|c| self.code(c)));
                let v: f64 = n.parse().map_err(|_| format!("“{n}” isn’t a number."))?;
                if self.zx80 && v > 32767.0 {
                    return Err(format!("{n} is too big: the ZX80 counts up to 32767."));
                }
                if numbers && !self.zx80 {
                    out.push(NUMBER);
                    out.extend(to_float(v).ok_or(format!("{n} is too big."))?);
                }
            } else {
                let letters = s[i..].iter().take_while(|c| c.is_ascii_alphabetic()).count();
                let word = self.words.iter().find(|(w, _)| s[i..].starts_with(w) && (letters == 0 || w.iter().take_while(|c| c.is_ascii_alphabetic()).count() == letters));
                if let Some((w, code)) = word {
                    out.push(*code);
                    i += w.len();
                    command = self.name(*code) == Some("THEN");
                } else if letters > 0 {
                    while s.get(i).is_some_and(|c| c.is_ascii_alphanumeric()) {
                        out.push(self.code(s[i]).unwrap());
                        i += 1;
                    }
                } else {
                    let n = out.len();
                    i += self.one(&s[i..], &mut out);
                    if out.len() == n {
                        return Err(format!("There’s no “{c}” on a {}.", if self.zx80 { "ZX80" } else { "ZX81" }));
                    }
                }
            }
        }
        Ok(out)
    }

    /// The keys to press for codes. What a key can't make is left out.
    pub fn keys(&self, codes: &[u8]) -> Vec<u16> {
        const FUNCTION: u16 = SHIFTED | 0x60;
        const GRAPHICS: u16 = SHIFTED | 0x41;
        let mut out = vec![];
        for &c in codes {
            if let Some(k) = self.keys.get(&c) {
                out.push(*k);
            } else if let Some(k) = self.functions.get(&c) {
                out.extend([FUNCTION, *k]);
            } else if c >= 0xE6 {
                out.extend(self.keys.get(&(c - 0xC0)));
            } else if !self.zx80 && c & 0x40 == 0 {
                if let Some(k) = self.graphics.get(&c).or(self.keys.get(&(c & 0x7F))) {
                    out.extend([GRAPHICS, *k, GRAPHICS]);
                }
            }
        }
        out
    }

    // MARK: Programs

    pub fn program(&self) -> u16 {
        PROGRAM[self.zx80 as usize]
    }
    /// Lines as the program has them: number, address of the text, and the text without its end.
    pub fn lines(&self, b: &Bus) -> Vec<(u16, u16, Vec<u8>)> {
        let mut a = self.program();
        let end = b.word(if self.zx80 { 0x4008 } else { 0x400C });
        let mut out = vec![];
        while a < end && a >= 0x4000 && out.len() < 10_000 {
            let n = (b.peek(a) as u16) << 8 | b.peek(a + 1) as u16;
            if n >= 0x4000 {
                break;
            }
            let (from, length) = if self.zx80 {
                (a + 2, (a + 2..end).position(|i| b.peek(i) == 0x76).unwrap_or(0))
            } else {
                (a + 4, (b.word(a + 2) as usize).saturating_sub(1))
            };
            if from as usize + length >= end as usize {
                break;
            }
            out.push((n, a, (0..length as u16).map(|i| b.peek(from + i)).collect()));
            a = from + length as u16 + 1;
        }
        out
    }
    pub fn listing(&self, b: &Bus) -> Vec<BasicLine> {
        self.lines(b).into_iter().map(|(n, a, l)| BasicLine { number: n as u32, address: a as u32, text: format!("{n} {}", self.text(&l)) }).collect()
    }
    /// A line's text. What isn't characters is in hex, as \{76}: a REM with any's likely to be machine code, and is all in hex.
    pub fn text(&self, l: &[u8]) -> String {
        let hex = |b: &[u8]| format!("\\{{{}}}", b.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" "));
        let mut out = String::new();
        let (mut i, mut quoted) = (0, false);
        while i < l.len() {
            let c = l[i];
            i += 1;
            if c == NUMBER && !self.zx80 {
                i += 5;
                continue;
            }
            if self.characters.get(c as usize) == Some(&'"') {
                quoted = !quoted;
            }
            if let Some(t) = self.listed(c) {
                out += &t;
                continue;
            }
            match self.name(c) {
                Some("REM") => {
                    out += "REM ";
                    let rest = &l[i..];
                    let sign = |c: &u8| self.zx80 && self.name(*c).is_some_and(|n| n.len() == 1);
                    if rest.iter().all(|c| c & 0x40 == 0 || sign(c)) {
                        rest.iter().for_each(|c| out += &self.listed(*c).unwrap_or_else(|| self.name(*c).unwrap().into()));
                    } else {
                        out += &hex(rest);
                    }
                    return out;
                }
                Some(n) if quoted && !(n.len() == 1 || c == 0xC0) => out += &hex(&[c]),
                Some(n) if quoted || !n.starts_with(|c: char| c.is_ascii_alphabetic()) => out += n,
                Some(n) => {
                    if out.ends_with(|c: char| c.is_ascii_alphanumeric() || matches!(c, '"' | ')' | '$')) {
                        out.push(' ');
                    }
                    out += n;
                    if !matches!(n, "RND" | "INKEY$" | "PI") {
                        out.push(' ');
                    }
                }
                None => out += &hex(&[c]),
            }
        }
        out.trim_end().into()
    }

    /// A program's bytes, from its lines' numbers and what's in them.
    pub fn build(&self, lines: &std::collections::BTreeMap<u16, Vec<u8>>) -> Vec<u8> {
        let mut out = vec![];
        for (n, l) in lines {
            out.extend(n.to_be_bytes());
            if !self.zx80 {
                out.extend((l.len() as u16 + 1).to_le_bytes());
            }
            out.extend(l);
            out.push(0x76);
        }
        out
    }
    pub fn parse(&self, text: &str) -> Result<std::collections::BTreeMap<u16, Vec<u8>>, String> {
        let mut out = std::collections::BTreeMap::new();
        for (i, l) in text.lines().map(str::trim).enumerate().filter(|l| !l.1.is_empty()) {
            let n = l.find(|c: char| !c.is_ascii_digit()).unwrap_or(l.len());
            let number = l[..n].parse().ok().filter(|n| (1..=9999).contains(n));
            let number = number.ok_or(format!("Line {} needs a number from 1 to 9999: {l}", i + 1))?;
            let body = self.tokenise(&l[n..], true, true).map_err(|e| format!("Line {number}: {e}"))?;
            if body.is_empty() {
                out.remove(&number);
            } else {
                out.insert(number, body);
            }
        }
        Ok(out)
    }

    // MARK: Variables

    pub fn variables(&self, b: &Bus) -> Vec<Variable> {
        let mut out: Vec<Variable> = vec![];
        let mut a = b.word(if self.zx80 { 0x4008 } else { 0x4010 }) as u32;
        let peek = |a: u32| b.peek(a as u16);
        let word = |a: u32| b.word(a as u16) as u32;
        let float = |a: u32| number(from_float(&std::array::from_fn(|i| peek(a + i as u32))));
        let integer = |a: u32| (word(a) as i16).to_string();
        while (0x4000..0xFF00).contains(&a) && peek(a) != 0x80 && out.len() < 2000 {
            let (at, first) = (a, peek(a));
            let mut name = String::from(self.characters[first as usize & 0x1F | 0x20]);
            a += 1;
            let (value, kind);
            // The two number their kinds differently.
            let long = if self.zx80 { 2 } else { 5 };
            match first >> 5 {
                3 => {
                    value = if self.zx80 { integer(a) } else { float(a) };
                    kind = "number";
                    a += long;
                }
                k @ (2 | 5) if (k == 2) == self.zx80 => {
                    for _ in 0..255 {
                        let c = peek(a);
                        name.push(self.characters[c as usize & 63]);
                        a += 1;
                        if c & 0x80 != 0 {
                            break;
                        }
                    }
                    value = if self.zx80 { integer(a) } else { float(a) };
                    kind = "number";
                    a += long;
                }
                7 if self.zx80 => {
                    value = format!("{} TO {}, at line {}", integer(a), integer(a + 2), word(a + 4).wrapping_sub(1));
                    kind = "loop";
                    a += 6;
                }
                7 => {
                    value = format!("{} TO {} STEP {}, at line {}", float(a), float(a + 5), float(a + 10), word(a + 15).wrapping_sub(1));
                    kind = "loop";
                    a += 17;
                }
                4 if self.zx80 => {
                    name.push('$');
                    let n = (0..0x4000).find(|i| peek(a + i) == 1).unwrap_or(0);
                    value = format!("\"{}\"", self.string(b, a, n));
                    kind = "string";
                    a += n + 1;
                }
                5 => {
                    let n = peek(a) as u32 + 1;
                    let l: Vec<String> = (0..n.min(20)).map(|i| integer(a + 1 + i * 2)).collect();
                    name += &format!("({})", n - 1);
                    value = l.join(", ") + if n > 20 { "…" } else { "" };
                    kind = "array";
                    a += 1 + n * 2;
                }
                2 => {
                    name.push('$');
                    let n = word(a);
                    value = format!("\"{}\"", self.string(b, a + 2, n));
                    kind = "string";
                    a += 2 + n;
                }
                k @ (4 | 6) => {
                    let (n, sizes) = (word(a), peek(a + 2) as u32);
                    let of: Vec<u32> = (0..sizes).map(|i| word(a + 3 + i * 2)).collect();
                    let from = a + 3 + sizes * 2;
                    if k == 6 {
                        name.push('$');
                    }
                    name += &format!("({})", of.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","));
                    let data = (a + 2 + n).saturating_sub(from);
                    value = if k == 4 {
                        let l: Vec<String> = (0..(data / 5).min(20)).map(|i| float(from + i * 5)).collect();
                        l.join(", ") + if data / 5 > 20 { "…" } else { "" }
                    } else {
                        let each = of.last().copied().unwrap_or(1).max(1);
                        let l: Vec<String> = (0..(data / each).min(20)).map(|i| format!("\"{}\"", self.string(b, from + i * each, each))).collect();
                        l.join(", ")
                    };
                    kind = "array";
                    a += 2 + n;
                }
                _ => break,
            }
            out.push(Variable { name, value, address: at, kind });
        }
        out
    }
    fn string(&self, b: &Bus, a: u32, n: u32) -> String {
        (a..a + n.min(256)).map(|a| b.peek(a as u16)).map(|c| self.listed(c).or_else(|| self.name(c).map(String::from)).unwrap_or("?".into())).collect()
    }

    pub fn error(&self, code: u8) -> Option<&'static str> {
        let l: &[&str] = if self.zx80 {
            &["NEXT without FOR", "Undefined variable", "Subscript out of range", "Out of memory", "No room on the screen", "Overflow", "RETURN without GO SUB", "INPUT with no program running"]
        } else {
            &["NEXT without FOR", "Undefined variable", "Subscript out of range", "Out of memory", "No room on the screen", "Overflow", "RETURN without GOSUB", "INPUT with no program running", "",
                "Invalid argument", "Integer out of range", "VAL of what isn’t a number", "BREAK", "", "No program name"]
        };
        l.get(code as usize).copied().filter(|s| !s.is_empty())
    }
}

/// The ZX81's five bytes. None if it's too big.
pub fn to_float(v: f64) -> Option<[u8; 5]> {
    if v == 0.0 {
        return Some([0; 5]);
    }
    let mut e = v.abs().log2().floor() as i32 + 1;
    let mut m = (v.abs() * 2f64.powi(32 - e)).round() as u64;
    if m >> 32 != 0 {
        (m, e) = (m >> 1, e + 1);
    } else if m >> 31 == 0 {
        (m, e) = (m << 1, e - 1);
    }
    let x = e + 128;
    if x > 255 {
        return None;
    }
    if x < 1 {
        return Some([0; 5]);
    }
    let m = (m as u32 & 0x7FFF_FFFF | (v < 0.0) as u32 * 0x8000_0000).to_be_bytes();
    Some([x as u8, m[0], m[1], m[2], m[3]])
}
pub fn from_float(b: &[u8; 5]) -> f64 {
    if b[0] == 0 {
        return 0.0;
    }
    let m = u32::from_be_bytes([b[1], b[2], b[3], b[4]]);
    let v = (m | 0x8000_0000) as f64 * 2f64.powi(b[0] as i32 - 160);
    if m >> 31 != 0 { -v } else { v }
}
/// To the eight figures the ZX81 shows.
fn number(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let places = 7 - v.abs().log10().floor() as i32;
    if !(-6..=16).contains(&places) {
        return format!("{:E}", format!("{v:.7E}").parse::<f64>().unwrap());
    }
    let k = 10f64.powi(places);
    ((v * k).round() / k).to_string()
}

const VARIABLES_81: &str = "4000=ERR_NR 4001=FLAGS 4002=ERR_SP 4004=RAMTOP 4006=MODE 4007=PPC 4009=VERSN 400A=E_PPC 400C=D_FILE 400E=DF_CC 4010=VARS 4012=DEST 4014=E_LINE 4016=CH_ADD
    4018=X_PTR 401A=STKBOT 401C=STKEND 401E=BERG 401F=MEM 4022=DF_SZ 4023=S_TOP 4025=LAST_K 4027=DEBOUNCE 4028=MARGIN 4029=NXTLIN 402B=OLDPPC 402D=FLAGX 402E=STRLEN 4030=T_ADDR
    4032=SEED 4034=FRAMES 4036=COORDS 4038=PR_CC 4039=S_POSN 403B=CDFLAG 403C=PRBUFF 405D=MEMBOT 407D=PROGRAM";
const VARIABLES_80: &str = "4000=ERR_NR 4001=FLAGS 4002=PPC 4004=P_PTR 4006=E_PPC 4008=VARS 400A=E_LINE 400C=D_FILE 400E=DF_EA 4010=DF_END 4012=DF_SZ 4013=S_TOP 4015=X_PTR 4017=OLDPPC
    4019=FLAGX 401A=T_ADDR 401C=SEED 401E=FRAMES 4020=DEST 4022=RESULT 4024=S_POSN 4026=CH_ADD 4028=PROGRAM";
const ROUTINES_81: &str = "0000=START 0008=ERROR_1 0010=PRINT_A 0018=GET_CHAR 0020=NEXT_CHAR 0028=FP_CALC 0030=BC_SPACES 0038=INTERRUPT 0049=CH_ADD_1 0066=NMI 007E=K_UNSHIFT 00A5=K_SHIFT 00CC=K_FUNCT
    00F3=K_GRAPH 0111=TOKENS 01FC=LOAD_SAVE 0207=SLOW_FAST 0229=DISPLAY_1 0292=DISPLAY_3 02B5=DISPLAY_5 02BB=KEYBOARD 02E7=SET_FAST 02F6=SAVE 031E=OUT_BYTE 0340=LOAD 0347=NEXT_PROG 034C=IN_BYTE
    03A8=PROG_NAME 03C3=NEW 03CB=RAM_CHECK 03E5=INITIAL 0413=N_L_ONLY 0419=UPPER 0454=DOWN_KEY 0472=LOWER 0526=ADD_CHAR 0537=K_L_KEY 0576=LEFT 057F=RIGHT 058B=RUBOUT 059F=UP 05AF=FUNCTION
    05C4=EDIT 060C=NEWLINE 066C=NEXT_LINE 0676=STOP_LINE 06AE=REPORT 072C=LLIST 0730=LIST 07B4=NUMBER 07BD=DECODE 07EB=OUT_CODE 07F1=PRINT_CH 0808=ENTER_CH 0851=LPRINT_CH 0869=COPY 08E2=CLEAR_PRB
    08F5=PRINT_AT 0918=LOC_ADDR 094B=PRINT_TOKEN 099B=ONE_SPACE 099E=MAKE_ROOM 09D8=LINE_ADDR 09F2=NEXT_ONE 0A1F=LINE_ENDS 0A2A=CLS 0A60=RECLAIM 0A73=E_LINE_NO 0A98=OUT_NUM 0ACB=LPRINT 0ACF=PRINT
    0B6B=PRINT_STK 0BAF=PLOT 0C0E=SCROLL 0C29=SYNTAX 0CBA=LINE_SCAN 0CC1=LINE_RUN 0DA6=SYNTAX_Z 0DAB=IF 0DB9=FOR 0E2E=NEXT 0E6C=RAND 0E7C=CONT 0E81=GOTO 0E92=POKE 0EA7=FIND_INT 0EAF=RUN 0EB5=GOSUB
    0EC5=TEST_ROOM 0ED8=RETURN 0EE9=INPUT 0F23=FAST 0F2B=SLOW 0F32=PAUSE 0F46=BREAK_1 0F55=SCANNING 111C=LOOK_VARS 1321=LET 1409=DIM 1488=RESERVE 149A=CLEAR 14AD=CURSOR_IN 14BC=SET_MIN 14D9=DEC_TO_FP
    158A=FP_TO_BC 15DB=PRINT_FP 174C=SUBTRACT 1755=ADDITION 17C6=MULTIPLY 1882=DIVISION 199D=CALCULATE 1E00=CHARACTERS";
const ROUTINES_80: &str = "0000=START 0008=ERROR_1 0010=PRINT_A 0018=GET_CHAR 0020=NEXT_CHAR 0028=FP_CALC 0030=BC_SPACES 0038=INTERRUPT 0055=CH_ADD_1 006C=K_UNSHIFT 0093=K_SHIFT 00BA=TOKENS 013C=DISPLAY
    013F=KEYBOARD 01AD=DISPLAY_LINES 01B6=SAVE 01F8=LOAD_SAVE 0206=LOAD 0261=RAM_CHECK 0283=MAIN_EXEC 0293=AUTO_LIST 02F7=MAIN_LOOP 0372=ED_KEYS 0408=NEWLINE 0444=NEXT_LINE 0488=REPORT 0560=PRINT_CH
    0584=PRINT_TOKEN 05A8=TOKEN_ADDR 05C2=CLEAR_REST 05D5=MAKE_ROOM 060A=LINE_ADDR 0624=NEXT_ONE 0666=RECLAIM 0679=E_LINE_NO 06A1=OUT_NUM 0747=CLS 07BE=SYNTAX 0934=GOTO 0943=GOSUB 0965=RETURN 099A=INPUT
    09D1=POKE 09E1=SCANNING 0B3B=LOOK_VARS 0BED=RND 0BC0=FUNCTIONS 0C10=STR 0C24=PEEK 0C28=CHR 0C38=TL 0C3D=LET 0D0A=CLEAR 0D18=ALPHANUM 0E00=CHARACTERS";
