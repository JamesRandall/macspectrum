//! A Z80 assembler, for patches and for whole programs: labels, ORG, EQU,
//! DB, DW, DS, ALIGN, IF, REPEAT, INCLUDE and INCBIN, in the way Maxam and rasm write them.

use crate::disasm;
use crate::expr::{self, Scope};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub struct Line {
    pub address: u16,
    pub bytes: Vec<u8>,
    pub source: String,
    /// Which of the files, and its line in it.
    pub file: usize,
    pub line: u32,
}

#[derive(Default, Debug)]
pub struct Program {
    pub lines: Vec<Line>,
    pub labels: Vec<(String, u16)>,
    pub files: Vec<String>,
    /// From RUN or ENT, or the first byte.
    pub entry: Option<u16>,
}

struct Form {
    operands: Vec<String>,
    prefix: Vec<u8>,
    op: u8,
}

/// Every instruction, by its name.
fn forms() -> &'static HashMap<String, Vec<Form>> {
    static F: OnceLock<HashMap<String, Vec<Form>>> = OnceLock::new();
    F.get_or_init(|| {
        let mut m: HashMap<String, Vec<Form>> = HashMap::new();
        let mut add = |t: String, prefix: &[u8], op: u8| {
            if t.is_empty() {
                return;
            }
            let (n, o) = t.split_once(' ').unwrap_or((&t, ""));
            let operands: Vec<String> = o.split(',').filter(|s| !s.is_empty()).map(String::from).collect();
            let v = m.entry(n.into()).or_default();
            // (The first way to write each is the usual one.)
            if !v.iter().any(|f| f.operands == operands) {
                v.push(Form { operands, prefix: prefix.to_vec(), op });
            }
        };
        for op in 0..=255u8 {
            if !matches!(op, 0xCB | 0xDD | 0xED | 0xFD) {
                add(disasm::main(op), &[], op);
            }
        }
        for op in 0..=255u8 {
            add(disasm::cb(op), &[0xCB], op);
            add(disasm::ed(op), &[0xED], op);
        }
        for (p, r) in [(0xDD, "ix"), (0xFD, "iy")] {
            for op in 0..=255u8 {
                if !matches!(op, 0xCB | 0xDD | 0xED | 0xFD) {
                    if let Some(t) = disasm::indexed(op, r) {
                        add(t, &[p], op);
                    }
                }
                add(disasm::indexed_cb(op, r), &[p, 0xCB], op);
            }
        }
        m
    })
}

struct Labels<'a> {
    own: &'a HashMap<String, i64>,
    outer: &'a dyn Scope,
    here: u16,
    /// The last main label, for `.local` ones.
    parent: &'a str,
    /// The first time through, what isn't known yet is taken to be here.
    guess: bool,
}
impl Scope for Labels<'_> {
    fn name(&self, n: &str) -> Option<i64> {
        if n == "$" {
            return Some(self.here as i64);
        }
        let l = n.to_lowercase();
        if let Some(v) = self.own.get(&l).or_else(|| self.own.get(&format!("{}{l}", self.parent))) {
            return Some(*v);
        }
        self.outer.name(n).or(if self.guess { Some(self.here as i64) } else { None })
    }
    fn read(&self, a: u32, bytes: u32) -> u32 {
        self.outer.read(a, bytes)
    }
}

/// A line without its comment.
fn strip(l: &str) -> &str {
    let mut quote = None;
    for (i, c) in l.char_indices() {
        match (quote, c) {
            (None, ';') => return &l[..i],
            (None, '"') => quote = Some('"'),
            // (Not the one in AF'.)
            (None, '\'') if !l[..i].to_lowercase().ends_with("af") => quote = Some('\''),
            (Some(q), c) if q == c => quote = None,
            _ => {}
        }
    }
    l
}

/// Splits at commas that aren't in quotes or brackets.
fn split(s: &str) -> Vec<String> {
    let (mut out, mut depth, mut quote) = (vec![String::new()], 0, None);
    for c in s.chars() {
        match (quote, c) {
            (Some(q), _) => {
                if q == c {
                    quote = None;
                }
            }
            (None, '"') => quote = Some('"'),
            (None, '\'') if !out.last().unwrap().to_lowercase().ends_with("af") => quote = Some('\''),
            (None, '(' | '[') => depth += 1,
            (None, ')' | ']') => depth -= 1,
            (None, ',') if depth == 0 => {
                out.push(String::new());
                continue;
            }
            _ => {}
        }
        out.last_mut().unwrap().push(c);
    }
    let out: Vec<String> = out.into_iter().map(|s| s.trim().to_string()).collect();
    if out == [""] { vec![] } else { out }
}

/// Whether brackets go all round it.
fn bracketed(s: &str) -> Option<&str> {
    let inner = s.strip_prefix('(')?.strip_suffix(')')?;
    let mut d = 0;
    for c in inner.chars() {
        d += (c == '(') as i32 - (c == ')') as i32;
        if d < 0 {
            return None;
        }
    }
    Some(inner)
}

const REGISTERS: [&str; 24] = ["a", "b", "c", "d", "e", "h", "l", "f", "i", "r", "af", "bc", "de", "hl", "sp", "ix", "iy", "ixh", "ixl", "iyh", "iyl", "nz", "nc", "af'"];

fn instruction(name: &str, operands: &[String], here: u16, labels: &Labels) -> Result<Vec<u8>, String> {
    let list = forms().get(name).ok_or(format!("There’s no instruction “{name}”."))?;
    let plain = |s: &String| {
        let s: String = s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
        let s = s.replace("hx", "ixh").replace("lx", "ixl").replace("hy", "iyh").replace("ly", "iyl");
        if s == "(ix)" || s == "(iy)" { s.replace(')', "+0)") } else { s }
    };
    let mut o: Vec<String> = operands.to_vec();
    match (name, o.len()) {
        ("add" | "adc" | "sbc", 1) => o.insert(0, "a".into()),
        ("sub" | "and" | "or" | "xor" | "cp", 2) if plain(&o[0]) == "a" => {
            o.remove(0);
        }
        ("jp", 1) if matches!(plain(&o[0]).as_str(), "hl" | "ix" | "iy") => o[0] = format!("({})", o[0]),
        ("jp", 1) if matches!(plain(&o[0]).as_str(), "(ix+0)" | "(iy+0)") => {}
        ("ex", 2) if plain(&o[0]) == "hl" => o.swap(0, 1),
        _ => {}
    }
    let lower: Vec<String> = o.iter().map(plain).collect();
    let mut problem = None;
    'forms: for f in list {
        if f.operands.len() != o.len() {
            continue;
        }
        let (mut d, mut tail) = (None, vec![]);
        for (p, (text, l)) in f.operands.iter().zip(o.iter().zip(&lower)) {
            if p == l || (name == "jp" && l.trim_end_matches("+0)") == p.trim_end_matches(')') && p.starts_with("(i")) {
                continue;
            }
            let fixed = expr::eval(p, &Nothing).ok().filter(|_| !p.contains('*'));
            let (want, inner) = if let Some(v) = fixed {
                // BIT, IM and RST have their numbers in the opcode.
                if REGISTERS.contains(&l.as_str()) || expr::eval(text, labels) != Ok(v) {
                    continue 'forms;
                }
                continue;
            } else if p.ends_with("+$)") {
                let r = &p[1..3];
                let inner = match bracketed(l) {
                    Some(i) if i.starts_with(r) && i[2..].starts_with(['+', '-']) => i,
                    _ => continue 'forms,
                };
                ('$', format!("0{}", &inner[2..]))
            } else if let Some(k) = bracketed(p) {
                match (k, bracketed(text)) {
                    ("*" | "@", Some(i)) if !REGISTERS.contains(&i.trim().to_lowercase().as_str()) && !(i.trim().len() > 2 && matches!(&l[1..3], "ix" | "iy") && l[3..].starts_with(['+', '-'])) => (k.chars().next().unwrap(), i.into()),
                    _ => continue 'forms,
                }
            } else if matches!(p.as_str(), "*" | "@" | "~") {
                if REGISTERS.contains(&l.as_str()) || bracketed(text).is_some() {
                    continue 'forms;
                }
                (p.chars().next().unwrap(), text.clone())
            } else {
                continue 'forms;
            };
            let v = match expr::eval(&inner, labels) {
                Ok(v) => v as i32,
                Err(e) => {
                    problem = Some(e);
                    continue 'forms;
                }
            };
            let byte = |v: i32| if labels.guess || (-128..256).contains(&v) { Ok(v as u8) } else { Err(format!("{v} is too big for a byte.")) };
            match want {
                '@' if labels.guess || (-32768..65536).contains(&v) => tail.extend((v as u16).to_le_bytes()),
                '@' => return Err(format!("{v} is too big.")),
                '~' => {
                    let r = v - here as i32 - 2;
                    if !labels.guess && !(-128..128).contains(&r) {
                        return Err(format!("That’s too far for {}: use {}.", name.to_uppercase(), if name == "jr" { "JP" } else { "DEC B and JP NZ" }));
                    }
                    tail.push(r as u8);
                }
                '$' if labels.guess || (-128..128).contains(&v) => d = Some(v as u8),
                '$' => return Err(format!("{v} is too far from the index register.")),
                _ => tail.push(byte(v)?),
            }
        }
        let mut b = f.prefix.clone();
        let late = b.len() == 2;
        if !late {
            b.push(f.op);
        }
        b.extend(d.or(late.then_some(0)));
        if late {
            b.push(f.op);
        }
        b.extend(tail);
        return Ok(b);
    }
    Err(problem.unwrap_or(format!("{} can’t be used that way.", name.to_uppercase())))
}

struct Nothing;
impl Scope for Nothing {
    fn name(&self, _: &str) -> Option<i64> {
        None
    }
    fn read(&self, _: u32, _: u32) -> u32 {
        0
    }
}

#[derive(Clone)]
struct Source {
    text: String,
    file: usize,
    line: u32,
}

/// Brings in INCLUDEs, and finds the files.
fn gather(text: &str, path: Option<&Path>, files: &mut Vec<String>, depth: u32) -> Result<Vec<Source>, String> {
    if depth > 16 {
        return Err("The INCLUDEs go round in circles.".into());
    }
    let file = files.len();
    files.push(path.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
    let mut out = vec![];
    for (i, l) in text.lines().enumerate() {
        let s = strip(l).trim();
        let lower = s.to_lowercase();
        if let Some(r) = lower.strip_prefix("include").or(lower.strip_prefix("read")).filter(|r| r.starts_with([' ', '\t', '"', '\''])) {
            let name = s[s.len() - r.len()..].trim().trim_matches(['"', '\'']);
            let p = beside(path, name);
            let t = std::fs::read(&p).map_err(|e| format!("Line {}: {name} can’t be read: {e}", i + 1))?;
            out.extend(gather(&String::from_utf8_lossy(&t), Some(&p), files, depth + 1)?);
            continue;
        }
        out.push(Source { text: l.into(), file, line: i as u32 + 1 });
    }
    Ok(out)
}
fn beside(path: Option<&Path>, name: &str) -> PathBuf {
    path.and_then(|p| p.parent()).unwrap_or(Path::new("")).join(name.replace('\\', "/"))
}

/// A file and all it includes.
pub fn assemble_file(path: &Path, outer: &dyn Scope) -> Result<Program, String> {
    let t = std::fs::read(path).map_err(|e| e.to_string())?;
    build(&String::from_utf8_lossy(&t), Some(path), 0x4000, outer)
}
pub fn assemble(text: &str, at: u16, outer: &dyn Scope) -> Result<Program, String> {
    build(text, None, at, outer)
}

/// Directives that mean nothing by themselves.
const NEED_MORE: [&str; 9] = ["byte", "text", "word", "align", "db", "dw", "ds", "org", "incbin"];
const DIRECTIVES: [&str; 26] = [
    "org", "equ", "db", "defb", "dm", "defm", "byte", "text", "dw", "defw", "word", "ds", "defs", "rmem", "align", "incbin", "if", "else", "endif", "repeat", "rend", "run", "ent", "end", "nolist", "list",
];

fn build(text: &str, path: Option<&Path>, at: u16, outer: &dyn Scope) -> Result<Program, String> {
    let mut files = vec![];
    let source = gather(text, path, &mut files, 0)?;
    let mut labels: HashMap<String, i64> = HashMap::new();
    let mut names: HashMap<String, String> = HashMap::new();
    let mut result = Program::default();
    // Until the labels settle, then once more to be strict.
    for pass in 0..4 {
        let last = pass == 3;
        let before = labels.clone();
        result = one_pass(&source, &files, at, outer, &mut labels, &mut names, !last)?;
        if last && before != labels {
            return Err("The labels won’t settle: something depends on itself.".into());
        }
    }
    result.labels = labels.iter().filter(|l| (0..0x10000).contains(l.1)).map(|(k, v)| (names.get(k).cloned().unwrap_or(k.clone()), *v as u16)).collect();
    result.labels.sort_by_key(|l| (l.1, l.0.clone()));
    result.files = files;
    Ok(result)
}

fn one_pass(source: &[Source], files: &[String], at: u16, outer: &dyn Scope, labels: &mut HashMap<String, i64>, names: &mut HashMap<String, String>, guess: bool) -> Result<Program, String> {
    let mut p = Program::default();
    let mut here = at;
    let mut parent = String::new();
    let mut seen: HashMap<String, ()> = HashMap::new();
    let mut ifs: Vec<(bool, bool)> = vec![];
    let mut repeats: Vec<(usize, i64)> = vec![];
    let mut i = 0;
    let mut total = 0usize;
    'lines: while i < source.len() {
        let s = &source[i];
        i += 1;
        let place = || {
            let f = Path::new(&files[s.file]).file_name().map(|f| format!("{}, line {}", f.to_string_lossy(), s.line));
            f.unwrap_or(format!("Line {}", s.line))
        };
        let fail = |e: String| format!("{}: {e}", place());
        let mut rest = strip(&s.text).trim();
        let mut shown = false;
        let mut labelled = false;
        // A line can have several, with colons between.
        loop {
            let word_end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || "_.@'".contains(c))).unwrap_or(rest.len());
            let word = &rest[..word_end];
            if word.is_empty() {
                if rest.starts_with(':') {
                    rest = rest[1..].trim();
                    continue;
                }
                if rest.is_empty() {
                    break;
                }
                return Err(fail(format!("“{rest}” doesn’t make sense.")));
            }
            let lower = word.to_lowercase();
            let running = ifs.iter().all(|f| f.0);
            let after = rest[word_end..].trim_start();
            // (`text:` is a label, though TEXT with something after it is DB.)
            let is_label = |w: &str| after.starts_with(':') && NEED_MORE.contains(&w);
            let is_op = |w: &str| forms().contains_key(w) || DIRECTIVES.contains(&w) && !(w == lower && is_label(w));
            let after_word = after.split(|c: char| c.is_whitespace() || c == '(').next().unwrap_or("").to_lowercase();
            // A label: with a colon, first on the line, or before EQU.
            if !is_op(&lower) || after_word == "equ" || after.starts_with('=') {
                let mut after = after;
                if !running {
                    break;
                }
                let bare = word.trim_start_matches('.');
                // `.loop` is a label in Maxam, and one within the last label elsewhere: it answers to both.
                let key = if word.starts_with('.') && !parent.is_empty() && seen.contains_key(&bare.to_lowercase()) { format!("{parent}.{}", bare.to_lowercase()) } else { bare.to_lowercase() };
                let value = if after_word == "equ" || after.starts_with('=') {
                    let e = if after.starts_with('=') { &after[1..] } else { &after[3..] };
                    let l = Labels { own: labels, outer, here, parent: &parent, guess };
                    let v = expr::eval(e.trim(), &l).map_err(fail)?;
                    after = "";
                    v
                } else {
                    if !word.starts_with('.') {
                        parent = key.clone();
                    }
                    here as i64
                };
                if labelled && !after.starts_with(':') {
                    return Err(fail(format!("There’s no instruction “{word}”.")));
                }
                labelled = true;
                if after.is_empty() || after.starts_with(':') || is_op(&after_word.trim_end_matches(':').to_lowercase()) || word.starts_with('.') || s.text.starts_with(word) {
                    if seen.insert(key.clone(), ()).is_some() && repeats.is_empty() {
                        return Err(fail(format!("“{word}” is there twice.")));
                    }
                    if word.starts_with('.') && !parent.is_empty() && key == bare.to_lowercase() {
                        labels.insert(format!("{parent}.{key}"), value);
                        names.insert(format!("{parent}.{key}"), format!("{parent}.{bare}"));
                    }
                    labels.insert(key.clone(), value);
                    names.insert(key, bare.into());
                    if !shown && value == here as i64 {
                        p.lines.push(Line { address: here, bytes: vec![], source: s.text.clone(), file: s.file, line: s.line });
                        shown = true;
                    }
                    rest = after.trim_start_matches(':').trim_start();
                    continue;
                }
                return Err(fail(format!("There’s no instruction “{word}”.")));
            }
            // Up to a colon, except in quotes.
            let (mut end, mut quote) = (after.len(), None);
            for (k, c) in after.char_indices() {
                match (quote, c) {
                    (Some(q), c) if q == c => quote = None,
                    (Some(_), _) => {}
                    (None, '"') => quote = Some('"'),
                    (None, '\'') if !after[..k].to_lowercase().ends_with("af") => quote = Some('\''),
                    (None, ':') => {
                        end = k;
                        break;
                    }
                    _ => {}
                }
            }
            let arguments = after[..end].trim();
            rest = after[end..].trim_start_matches(':').trim_start();
            let l = Labels { own: labels, outer, here, parent: &parent, guess };
            let value = |e: &str| expr::eval(e, &l).map_err(fail);
            match lower.as_str() {
                "if" => {
                    let yes = running && value(arguments)? != 0;
                    ifs.push((yes, yes || !running));
                    continue;
                }
                "else" => {
                    let f = ifs.last_mut().ok_or_else(|| fail("There’s no IF for that.".into()))?;
                    f.0 = !f.1;
                    f.1 = true;
                    continue;
                }
                "endif" => {
                    ifs.pop().ok_or_else(|| fail("There’s no IF for that.".into()))?;
                    continue;
                }
                _ if !running => continue,
                _ => {}
            }
            let list = split(arguments);
            let mut bytes = vec![];
            match lower.as_str() {
                "org" => {
                    here = value(list.first().map_or("", |s| s))? as u16;
                    continue;
                }
                "nolist" | "list" => continue,
                "end" => break 'lines,
                "run" | "ent" => {
                    p.entry = Some(if arguments.is_empty() { here } else { value(&list[0])? as u16 });
                    continue;
                }
                "repeat" => {
                    repeats.push((i, value(arguments)?));
                    continue;
                }
                "rend" => {
                    let r = repeats.last_mut().ok_or_else(|| fail("There’s no REPEAT for that.".into()))?;
                    r.1 -= 1;
                    if r.1 > 0 { i = r.0 } else { repeats.pop(); }
                    continue;
                }
                "db" | "defb" | "dm" | "defm" | "byte" | "text" => {
                    for a in &list {
                        let q = a.chars().next().filter(|c| matches!(c, '"' | '\''));
                        match q {
                            Some(q) if a.len() != 3 && a.ends_with(q) && a.len() > 1 => bytes.extend(a[1..a.len() - 1].chars().map(|c| if c == '£' { 0xA3 } else { c as u32 as u8 })),
                            _ => {
                                let v = value(a)? as i32;
                                if !guess && !(-128..256).contains(&v) {
                                    return Err(fail(format!("{v} is too big for a byte.")));
                                }
                                bytes.push(v as u8);
                            }
                        }
                    }
                }
                "dw" | "defw" | "word" => {
                    for a in &list {
                        bytes.extend((value(a)? as u16).to_le_bytes());
                    }
                }
                "ds" | "defs" | "rmem" => {
                    let n = value(list.first().map_or("", |s| s))?;
                    let fill = if list.len() > 1 { value(&list[1])? as u8 } else { 0 };
                    if !(0..=65536).contains(&n) {
                        return Err(fail("That’s too much space.".into()));
                    }
                    bytes = vec![fill; n as usize];
                }
                "align" => {
                    let n = value(list.first().map_or("", |s| s))?.clamp(1, 32768) as usize;
                    bytes = vec![0; (n - here as usize % n) % n];
                }
                "incbin" => {
                    let name = list.first().map_or("", |s| s).trim_matches(['"', '\'']);
                    let f = beside(Some(Path::new(&files[s.file])), name);
                    bytes = std::fs::read(&f).map_err(|e| fail(format!("{name} can’t be read: {e}")))?;
                    if list.len() > 1 {
                        let from = value(&list[1])?.max(0) as usize;
                        bytes.drain(..from.min(bytes.len()));
                    }
                    if list.len() > 2 {
                        bytes.truncate(value(&list[2])?.max(0) as usize);
                    }
                }
                _ => bytes = instruction(&lower, &list, here, &l).map_err(fail)?,
            }
            total += bytes.len();
            if total > 1 << 17 {
                return Err(fail("There’s more than fits in memory.".into()));
            }
            let n = bytes.len();
            p.lines.push(Line { address: here, bytes, source: if shown { String::new() } else { s.text.clone() }, file: s.file, line: s.line });
            shown = true;
            here = here.wrapping_add(n as u16);
        }
    }
    if !ifs.is_empty() {
        return Err("There’s an IF with no ENDIF.".into());
    }
    if p.entry.is_none() {
        p.entry = p.lines.iter().find(|l| !l.bytes.is_empty()).map(|l| l.address);
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything the disassembler writes, the assembler reads back as the same bytes (or a shorter way to say it).
    #[test]
    fn reads_what_the_disassembler_writes() {
        let mut wrong = vec![];
        let mut tried = 0;
        for prefix in [&[][..], &[0xCB], &[0xED], &[0xDD], &[0xFD], &[0xDD, 0xCB, 0xFE], &[0xFD, 0xCB, 5]] {
            for op in 0..=255u8 {
                let mut b = prefix.to_vec();
                b.extend([op, 0x34, 0x12, 0x56]);
                let show = |b: &[u8]| disasm::disassemble(0x8000, &|a| b.get((a - 0x8000) as usize).copied().unwrap_or(0), &|_| None);
                let d = show(&b);
                if d.text.starts_with("db") {
                    continue;
                }
                tried += 1;
                match assemble(&format!(" {}", d.text), 0x8000, &Nothing) {
                    Ok(p) => {
                        let got: Vec<u8> = p.lines.iter().flat_map(|l| l.bytes.clone()).collect();
                        if got != d.bytes && show(&got).text != d.text {
                            wrong.push(format!("{}: {:02X?} not {:02X?}", d.text, got, d.bytes));
                        }
                    }
                    Err(e) => wrong.push(format!("{}: {e}", d.text)),
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        assert!(tried > 1200, "{tried}");
    }

    #[test]
    fn a_label_can_be_a_directive() {
        let p = assemble("ld hl,text\nret\ntext: db \"it's: a, b\",0", 0x8000, &Nothing).unwrap();
        assert_eq!(p.lines.iter().flat_map(|l| l.bytes.clone()).collect::<Vec<_>>(), b"\x21\x04\x80\xC9it's: a, b\0");
    }
    #[test]
    fn assembles_programs() {
        let p = assemble("org &8000\nstart: ld hl,message\n.loop ld a,(hl) : or a : ret z\n inc hl\n call txt\n jr loop\nmessage db \"Hi, you: it's\",13,10,0 ; hello\ntxt equ &BB5A\nif 1\n repeat 2\n nop\n rend\nelse\n halt\nendif\n ld a,'A'\n ld (ix-3),low+1\nlow equ 4\n run start\n", 0, &Nothing).unwrap();
        let b: Vec<u8> = p.lines.iter().flat_map(|l| l.bytes.clone()).collect();
        assert_eq!(b[..12], [0x21, 0x0C, 0x80, 0x7E, 0xB7, 0xC8, 0x23, 0xCD, 0x5A, 0xBB, 0x18, 0xF7]);
        assert_eq!(b[12..], [&b"Hi, you: it's\r\n\0\0\0\x3E"[..], &[65, 0xDD, 0x36, 0xFD, 5]].concat());
        assert_eq!(p.entry, Some(0x8000));
        for bad in ["ld b,300", "jr &9000", "foo a", "ld hl,nowhere", "a1:\na1:", "ld (ix+200),1", "if 1"] {
            assert!(assemble(bad, 0x8000, &Nothing).is_err(), "{bad}");
        }
    }
}
