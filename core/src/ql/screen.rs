//! The QL's characters: as Unicode, and as they are on the screen.

use super::bus::*;

/// From 0x7F. (181's a sign of the QL's own, which its later systems made the euro.)
const HIGH: &str = "©äãåéöõøüçñæœáàâëèêïíìîóòôúùûß¢¥`ÄÃÅÉÖÕØÜÇÑÆŒαδθλµπφ¡¿€§¤«»°÷←→↑↓";

pub fn character(b: u8) -> char {
    match b {
        0x60 => '£',
        10 => '\n',
        9 => '\t',
        0..=31 => ' ',
        0x20..=0x7E => b as char,
        _ => HIGH.chars().nth(b as usize - 0x7F).unwrap_or(' '),
    }
}
/// What the QL has for a character: a question mark if nothing.
pub fn byte(c: char) -> u8 {
    match c {
        '£' => 0x60,
        '‘' | '’' => b'\'',
        '“' | '”' => b'"',
        '`' => 0x9F,
        '\0'..='~' => c as u8,
        _ => HIGH.chars().position(|h| h == c).map_or(b'?', |i| 0x7F + i as u8),
    }
}

/// A window on the screen, from its channel.
pub struct Window {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    /// How far apart characters are.
    pub across: usize,
    pub down: usize,
    pub fonts: [u32; 2],
    pub number: usize,
}

impl Bus {
    /// Where QDOS keeps its variables: Minerva moves them for a second screen.
    pub fn system(&self) -> Option<u32> {
        [0x28000, 0x30000].into_iter().find(|a| self.word(*a) == 0xD254)
    }
    /// The windows that are open.
    pub fn windows(&self) -> Vec<Window> {
        let Some(sv) = self.system() else { return vec![] };
        let (base, top) = (self.long(sv + 0x78), self.long(sv + 0x7C));
        if base < RAM as u32 || top < base || top > self.ram_top as u32 || top - base > 4096 {
            return vec![];
        }
        (0..(top - base) / 4).filter_map(|n| {
            let c = self.long(base + 4 * n);
            if c < RAM as u32 || c as usize + 0x80 > self.ram_top || c & 1 != 0 {
                return None;
            }
            let w = |o: u32| self.word(c + 0x18 + o) as usize;
            let s = Window { x: w(0), y: w(2), width: w(4), height: w(6), across: w(14), down: w(16), fonts: [self.long(c + 0x18 + 18), self.long(c + 0x18 + 22)], number: n as usize };
            // (Nothing says it's a window but looking like one.)
            let fits = s.x + s.width <= 512 && s.y + s.height <= 256 && s.width > 0 && s.height > 0;
            let screen = self.long(c + 0x18 + 26);
            (fits && (6..=16).contains(&s.across) && (8..=20).contains(&s.down) && matches!(screen, 0x20000 | 0x28000) && s.fonts.iter().all(|f| *f != 0 && (*f as usize) < SPACE)).then_some(s)
        }).collect()
    }

    /// The characters on the screen: whichever windows they're in, in lines.
    pub fn screen_text(&self) -> Vec<String> {
        let mut out = vec![vec![' '; 85]; 26];
        let mut windows = self.windows();
        // The one that's most to do with what's there is the last opened.
        windows.sort_by_key(|w| w.number);
        let blank = &out.clone();
        for w in &windows {
            let glyphs = self.glyphs(w.fonts);
            for row in 0..w.height / w.down {
                for column in 0..w.width / w.across {
                    let (x, y) = (w.x + column * w.across, w.y + row * w.down);
                    let Some(c) = self.glyph_at(x, y, w.across, w.down, &glyphs) else { continue };
                    let (r, k) = ((y + 2) / 10, x / 6);
                    if c != ' ' && r < 26 && k < 85 && out[r][k] == blank[r][k] {
                        out[r][k] = c;
                    }
                }
            }
        }
        // Characters twice as wide leave a space after each.
        for l in &mut out {
            let wide = windows.iter().all(|w| w.across >= 12);
            if wide {
                *l = l.chunks(2).map(|p| p.iter().copied().find(|c| *c != ' ').unwrap_or(' ')).collect();
            }
        }
        let mut l: Vec<String> = out.into_iter().map(|l| l.into_iter().collect::<String>().trim_end().to_string()).collect();
        while l.last().is_some_and(|l| l.is_empty()) {
            l.pop();
        }
        // Hardly anything? It might be written where there's no window, as the start screen is.
        if l.iter().filter(|l| !l.is_empty()).count() < 3 {
            let loose = self.loose_text();
            if loose.len() > l.iter().filter(|l| !l.is_empty()).count() {
                return loose;
            }
        }
        l
    }

    /// The ROM's own fonts, which look like nothing else: the first character, how
    /// many more there are, and nine bytes for each with only five bits used.
    fn rom_fonts(&self) -> [u32; 2] {
        let mut l = (0..0xC000 - 1000usize).step_by(2).filter(|a| {
            let (first, count) = (self.mem[*a], self.mem[a + 1] as usize);
            matches!(first, 0x1F | 0x20 | 0x7F | 0x80) && (0x30..0xA0).contains(&count) && self.mem[a + 2..].iter().take(9 * count).filter(|b| **b & 0x83 != 0).count() < 20 && self.mem[a + 2..a + 200].iter().any(|b| *b != 0)
        }).map(|a| a as u32);
        let a = l.next().unwrap_or(0);
        [a, l.next().unwrap_or(a)]
    }
    /// Characters anywhere, with no windows to say where to look, as on the start screen.
    pub fn loose_text(&self) -> Vec<String> {
        let fonts = self.rom_fonts();
        if fonts[0] == 0 {
            return vec![];
        }
        let glyphs = self.glyphs(fonts);
        let mut out = vec![];
        let mut y = 0;
        while y < 247 {
            let mut line = String::new();
            let mut x = 0;
            while x < 506 {
                let word: String = (0..).map_while(|i| self.glyph_at(x + 6 * i, y, 6, 10, &glyphs).filter(|c| *c != ' ')).collect();
                let n = word.chars().count();
                // (One by itself is more likely to be part of a picture.)
                if n > 1 {
                    line = format!("{line:<0$}{word}", x / 6);
                }
                x += if n > 1 { 6 * n } else { 1 };
            }
            y += if line.is_empty() { 1 } else { 9 };
            if !line.is_empty() {
                out.push(line);
            }
        }
        out
    }

    /// Two fonts' characters by their nine rows of dots, five across.
    fn glyphs(&self, fonts: [u32; 2]) -> std::collections::HashMap<u64, char> {
        let mut m = std::collections::HashMap::new();
        for f in fonts {
            let (first, count) = (self.peek(f as usize) as usize, self.peek(f as usize + 1) as usize);
            for i in 0..=count {
                let g = (0..9).fold(0u64, |v, r| v << 6 | (self.peek(f as usize + 2 + i * 9 + r) >> 2) as u64 & 0x3F);
                let c = character((first + i) as u8);
                if first + i > 31 {
                    m.entry(g).or_insert(c);
                }
            }
        }
        m.insert(0, ' ');
        m
    }
    fn glyph_at(&self, x: usize, y: usize, across: usize, down: usize, glyphs: &std::collections::HashMap<u64, char>) -> Option<char> {
        if x + across > 512 || y + down.min(20) > 256 {
            return None;
        }
        let (sx, sy) = (if across >= 12 { 2 } else { 1 }, if down >= 18 { 2 } else { 1 });
        // The line above every character's blank, and so are the dots to its left.
        let paper = self.dot(x, y);
        if (1..10).any(|r| self.dot(x, y + r * sy) != paper) {
            return None;
        }
        let mut g = 0;
        for r in 0..9 {
            for c in 0..6 {
                g = g << 1 | (self.dot(x + c * sx, y + (r + 1) * sy) != paper) as u64;
            }
        }
        glyphs.get(&g).copied()
    }
}
