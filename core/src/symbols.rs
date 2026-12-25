//! Names for addresses: assemblers' symbol files, the ROM's own, and where source lines are.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

#[derive(Default)]
pub struct Symbols {
    /// Several can be at one address: the last named wins.
    by_address: BTreeMap<u32, String>,
    by_name: HashMap<String, u32>,
    /// The ROM's.
    system: BTreeMap<u32, String>,
    pub files: Vec<String>,
    /// Address, file, line; in order. Line 0 ends some code.
    lines: Vec<(u32, u32, u32)>,
}
impl Symbols {
    pub fn len(&self) -> usize {
        self.by_name.len()
    }
    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
    /// Forgets all but the ROM's.
    pub fn clear(&mut self) {
        let system = std::mem::take(&mut self.system);
        *self = Symbols { system, ..Symbols::default() };
    }
    pub fn set_system(&mut self, l: Vec<(u32, String)>) {
        self.system = l.into_iter().collect();
    }
    pub fn add(&mut self, name: &str, address: u32) {
        self.by_name.insert(name.to_lowercase(), address);
        self.by_address.insert(address, name.into());
    }
    pub fn address(&self, name: &str) -> Option<u32> {
        let l = name.to_lowercase();
        self.by_name.get(&l).copied().or_else(|| self.system.iter().find(|f| f.1.eq_ignore_ascii_case(name)).map(|f| *f.0))
    }
    pub fn exact(&self, a: u32) -> Option<&str> {
        self.by_address.get(&a).map(|s| s.as_str()).or_else(|| self.system.get(&a).map(|s| s.as_str()))
    }
    /// The symbol an address is in, and how far.
    pub fn at(&self, a: u32) -> Option<(&str, u32)> {
        if let Some(n) = self.exact(a) {
            return Some((n, 0));
        }
        let (from, n) = self.by_address.range(..=a).next_back()?;
        (a - from < 0x400).then_some((n, a - from))
    }
    /// "main", "main+$14".
    pub fn describe(&self, a: u32) -> Option<String> {
        self.at(a).map(|(s, off)| if off == 0 { s.into() } else { format!("{s}+${off:X}") })
    }
    pub fn name(&self, a: u32) -> String {
        self.describe(a).unwrap_or(format!("${a:04X}"))
    }

    pub fn search(&self, text: &str, max: usize) -> Vec<(&str, u32)> {
        let t = text.to_lowercase();
        let mut v: Vec<(&str, u32)> = self.by_address.iter().map(|(a, n)| (n.as_str(), *a)).chain(self.system.iter().map(|(a, n)| (n.as_str(), *a))).filter(|s| s.0.to_lowercase().contains(&t)).collect();
        v.sort_by_key(|s| (s.0.to_lowercase() != t, !s.0.to_lowercase().starts_with(&t), s.1));
        v.truncate(max);
        v
    }

    pub fn line(&self, a: u32) -> Option<(&str, u32)> {
        let i = self.lines.partition_point(|l| l.0 <= a);
        let l = self.lines[..i].last()?;
        (l.2 != 0).then(|| (self.files[l.1 as usize].as_str(), l.2))
    }
    /// The first address of a line, or the next with any code.
    pub fn line_address(&self, file: &str, line: u32) -> Option<(u32, u32)> {
        let tail = |p: &str| Path::new(p).file_name().map(|f| f.to_string_lossy().to_lowercase());
        let exact: Vec<u32> = (0..self.files.len() as u32).filter(|&i| self.files[i as usize] == file).collect();
        let files = if exact.is_empty() { (0..self.files.len() as u32).filter(|&i| tail(&self.files[i as usize]) == tail(file)).collect() } else { exact };
        self.lines.iter().filter(|l| files.contains(&l.1) && l.2 >= line && l.2 < line + 20).min_by_key(|l| (l.2, l.0)).map(|l| (l.0, l.2))
    }

    /// Takes in what the assembler found.
    pub fn take(&mut self, p: &crate::asm::Program) {
        // (A constant, from EQU, has a value but isn't the name of a place.)
        let places: std::collections::HashSet<u16> = p.lines.iter().map(|l| l.address).collect();
        for (n, a) in &p.labels {
            if places.contains(a) {
                self.add(n, *a as u32);
            } else {
                self.by_name.insert(n.to_lowercase(), *a as u32);
            }
        }
        let base = self.files.len() as u32;
        self.files.extend(p.files.iter().cloned());
        let mut end = None;
        for l in p.lines.iter().filter(|l| !l.bytes.is_empty()) {
            if let Some(e) = end.filter(|e| *e != l.address as u32) {
                self.lines.push((e, 0, 0));
            }
            self.lines.push((l.address as u32, base + l.file as u32, l.line));
            end = Some(l.address as u32 + l.bytes.len() as u32);
        }
        if let Some(e) = end {
            self.lines.push((e, 0, 0));
        }
        self.lines.sort_by_key(|l| (l.0, l.2 != 0));
        self.lines.dedup_by_key(|l| (l.0, l.2 == 0));
    }

    /// Reads a symbol file: rasm, sjasmplus, pasmo, WinAPE, Maxam or VICE's sort.
    pub fn load(&mut self, path: &Path) -> Result<usize, String> {
        let b = std::fs::read(path).map_err(|e| e.to_string())?;
        let before = self.len();
        for l in String::from_utf8_lossy(&b).lines() {
            if let Some((n, a)) = parse(l) {
                self.add(&n, a);
            }
        }
        if self.len() == before && before == 0 {
            return Err("There are no symbols in it.".into());
        }
        Ok(self.len() - before)
    }
}

/// A line with a name and an address, however it's put.
fn parse(l: &str) -> Option<(String, u32)> {
    let l = l.split(';').next()?.trim();
    let w: Vec<&str> = l.split([' ', '\t', '=', ',']).filter(|w| !w.is_empty()).collect();
    let marked = |w: &str| {
        let t = w.trim_end_matches(':');
        let h = t.strip_prefix(['&', '#', '$']).or(t.strip_prefix("0x")).or(t.strip_suffix(['h', 'H']))?;
        u32::from_str_radix(h, 16).ok().filter(|v| *v < 0x100000).map(|v| v as u32)
    };
    let bare = |w: &str| if (4..=6).contains(&w.len()) { u32::from_str_radix(w, 16).ok().filter(|v| *v < 0x100000).map(|v| v as u32) } else { None };
    let named = |w: &str| {
        let n = w.trim_end_matches(':').trim_start_matches('.');
        (n.starts_with(|c: char| c.is_ascii_alphabetic() || "_@".contains(c)) && !matches!(n.to_lowercase().as_str(), "equ" | "al" | "public" | "label")).then(|| n.to_string())
    };
    let i = w.iter().position(|w| marked(w).is_some()).or_else(|| w.iter().rposition(|w| bare(w).is_some()))?;
    let a = marked(w[i]).or_else(|| bare(w[i]))?;
    let n = w.iter().enumerate().filter(|(k, _)| *k != i).find_map(|(_, w)| named(w))?;
    Some((n, a))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_symbol_files() {
        for l in ["main equ &8000", "MAIN EQU 08000H", "main #8000 B0", "main: equ 0x00008000", "al 008000 .main", "main = $8000", "main 8000", "8000 main"] {
            let (n, a) = parse(l).unwrap_or_else(|| panic!("{l}"));
            assert_eq!((n.to_lowercase().as_str(), a), ("main", 0x8000), "{l}");
        }
    }
}
