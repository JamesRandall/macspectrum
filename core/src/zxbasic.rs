//! Sinclair BASIC as the Spectrum has it: its characters and keywords, programs
//! to text and back, and its variables.

/// Keywords from 0xA3 (SPECTRUM and PLAY are the 128's).
pub const TOKENS: [&str; 93] = [
    "SPECTRUM", "PLAY", "RND", "INKEY$", "PI", "FN", "POINT", "SCREEN$", "ATTR", "AT", "TAB", "VAL$", "CODE", "VAL", "LEN", "SIN", "COS", "TAN", "ASN", "ACS", "ATN", "LN", "EXP", "INT", "SQR", "SGN", "ABS", "PEEK", "IN", "USR", "STR$", "CHR$", "NOT", "BIN",
    "OR", "AND", "<=", ">=", "<>", "LINE", "THEN", "TO", "STEP", "DEF FN", "CAT", "FORMAT", "MOVE", "ERASE", "OPEN #", "CLOSE #", "MERGE", "VERIFY", "BEEP", "CIRCLE", "INK", "PAPER", "FLASH", "BRIGHT", "INVERSE", "OVER", "OUT", "LPRINT", "LLIST", "STOP", "READ", "DATA", "RESTORE",
    "NEW", "BORDER", "CONTINUE", "DIM", "REM", "FOR", "GO TO", "GO SUB", "INPUT", "LOAD", "LIST", "LET", "PAUSE", "NEXT", "POKE", "PRINT", "PLOT", "RUN", "SAVE", "RANDOMIZE", "IF", "CLS", "DRAW", "CLEAR", "RETURN", "COPY",
];

/// One of the Spectrum's characters as text.
pub fn character(c: u8) -> char {
    match c {
        0x5E => '↑',
        0x60 => '£',
        0x7F => '©',
        0x20..=0x7E => c as char,
        0x80..=0x8F => [' ', '▝', '▘', '▀', '▗', '▐', '▚', '▜', '▖', '▞', '▌', '▛', '▄', '▟', '▙', '█'][c as usize & 15],
        0x90..=0xA4 => char::from_u32(0x24B6 + c as u32 - 0x90).unwrap(),
        _ => '?',
    }
}

use crate::computer::{BasicLine, Variable};

/// A number as BASIC keeps it: five bytes, a short whole one or floating point.
pub fn number(b: &[u8]) -> f64 {
    if b[0] == 0 {
        let v = u16::from_le_bytes([b[2], b[3]]) as i32;
        return if b[1] == 0xFF { v - 0x10000 } else { v } as f64;
    }
    let m = u32::from_be_bytes([b[1] | 0x80, b[2], b[3], b[4]]) as f64 / 4294967296.0;
    let v = m * 2f64.powi(b[0] as i32 - 128);
    if b[1] & 0x80 != 0 { -v } else { v }
}
pub fn to_number(v: f64) -> [u8; 5] {
    if v == v.trunc() && v.abs() < 65536.0 {
        let n = (v as i32) as u16;
        let [l, h] = n.to_le_bytes();
        return [0, if v < 0.0 { 0xFF } else { 0 }, l, h, 0];
    }
    let (a, mut e) = (v.abs(), 0i32);
    let mut m = a;
    while m >= 1.0 {
        m /= 2.0;
        e += 1;
    }
    while m < 0.5 {
        m *= 2.0;
        e -= 1;
    }
    let mut n = (m * 4294967296.0).round();
    if n >= 4294967296.0 {
        n /= 2.0;
        e += 1;
    }
    let b = (n as u32).to_be_bytes();
    [(e + 128).clamp(1, 255) as u8, b[0] & 0x7F | if v < 0.0 { 0x80 } else { 0 }, b[1], b[2], b[3]]
}
/// As PRINT would show it, near enough.
pub fn show(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let e = v.abs().log10().floor() as i32;
    if !(-6..9).contains(&e) {
        let t = format!("{:.7}", v / 10f64.powi(e));
        return format!("{}E{}{}", t.trim_end_matches('0').trim_end_matches('.'), if e < 0 { "-" } else { "+" }, e.abs());
    }
    let t = format!("{:.*}", (8 - e).max(0) as usize - (e < 0) as usize, v);
    if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.').into() } else { t }
}

fn token(c: u8) -> &'static str {
    TOKENS[c as usize - 0xA3]
}
/// Whether a keyword's written with a space after it (the functions of nothing aren't).
fn spaced(c: u8) -> bool {
    !matches!(c, 0xA5..=0xA7 | 0xC7..=0xC9)
}

/// A line's body as text, without its numbers' hidden halves. Colours and other controls become `{16 2}`.
pub fn text(b: &[u8], is_128: bool) -> String {
    let mut out = String::new();
    let mut i = 0;
    let mut quoted = false;
    while i < b.len() {
        let c = b[i];
        i += 1;
        match c {
            0x0D => break,
            0x0E if !quoted => i += 5,
            0x10..=0x15 => {
                out += &format!("{{{c} {}}}", b.get(i).copied().unwrap_or(0));
                i += 1;
            }
            0x16 | 0x17 => {
                out += &format!("{{{c} {} {}}}", b.get(i).copied().unwrap_or(0), b.get(i + 1).copied().unwrap_or(0));
                i += 2;
            }
            0..=0x1F => out += &format!("{{{c}}}"),
            0xA3.. if is_128 || c >= 0xA5 => {
                let t = token(c);
                // (Leading space, unless there's one, as LIST does for words.)
                if !quoted && t.starts_with(|c: char| c.is_ascii_alphabetic()) && out.ends_with(|c: char| c.is_ascii_alphanumeric() || matches!(c, '$' | '"' | ')' | ':')) {
                    out.push(' ');
                }
                out += t;
                if spaced(c) {
                    out.push(' ');
                }
            }
            _ => {
                quoted ^= c == b'"';
                out.push(character(c));
            }
        }
    }
    out.trim_end().into()
}

/// The program in some memory: `at` is the address it starts at.
pub fn list(m: &[u8], at: u32, is_128: bool) -> Vec<BasicLine> {
    let mut out = vec![];
    let mut i = 0;
    while i + 4 < m.len() && m[i] < 0x40 {
        let n = (m[i] as u32) << 8 | m[i + 1] as u32;
        let length = u16::from_le_bytes([m[i + 2], m[i + 3]]) as usize;
        let Some(b) = m.get(i + 4..i + 4 + length) else { break };
        out.push(BasicLine { number: n, address: at + i as u32, text: text(b, is_128) });
        i += 4 + length;
    }
    out
}

/// What a keyword's code is, if some text starts with one, and how long it is there.
/// Spaces in GO TO, DEF FN and OPEN # don't matter.
pub fn keyword(t: &str, is_128: bool) -> Option<(u8, usize)> {
    let upper = t.to_uppercase();
    if upper.len() != t.len() {
        return keyword_in(&t.chars().map(|c| c.to_ascii_uppercase()).collect::<String>(), is_128);
    }
    keyword_in(&upper, is_128)
}
fn keyword_in(t: &str, is_128: bool) -> Option<(u8, usize)> {
    let mut best: Option<(u8, usize)> = None;
    for (i, k) in TOKENS.iter().enumerate().skip(if is_128 { 0 } else { 2 }) {
        let mut rest = t;
        let mut ok = true;
        for c in k.chars() {
            if c == ' ' {
                rest = rest.trim_start_matches(' ');
                continue;
            }
            match rest.strip_prefix(c) {
                Some(r) => rest = r,
                None => {
                    ok = false;
                    break;
                }
            }
        }
        let n = t.len() - rest.len();
        // (TO isn't in TOTAL.)
        let word = k.ends_with(|c: char| c.is_ascii_alphabetic());
        if ok && !(word && rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '$' || c == '_')) && best.is_none_or(|b| b.1 < n) {
            best = Some((i as u8 + 0xA3, n));
        }
    }
    best
}

/// A character's code, if the Spectrum has it.
pub fn code(c: char) -> Option<u8> {
    match c {
        '£' => Some(0x60),
        '©' => Some(0x7F),
        '↑' => Some(0x5E),
        ' '..='~' if c != '`' => Some(c as u8),
        _ => (0x80..=0xA4u8).find(|x| character(*x) == c && *x != 0x80),
    }
}

/// One line's body, from text. Numbers get their five bytes.
fn tokenise_body(t: &str, is_128: bool) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = vec![];
    let mut rest = t.trim_start();
    let (mut quoted, mut remark) = (false, false);
    // DEF FN's parameters keep room for their values.
    let mut define = 0;
    while let Some(c) = rest.chars().next() {
        if c == '{' {
            // {16 2}: characters by their codes.
            if let Some(e) = rest.find('}') {
                let l: Option<Vec<u8>> = rest[1..e].split_whitespace().map(|x| x.parse().ok()).collect();
                if let Some(l) = l.filter(|l| !l.is_empty()) {
                    out.extend(l);
                    rest = &rest[e + 1..];
                    continue;
                }
            }
        }
        if quoted || remark {
            quoted ^= c == '"' && !remark;
            out.push(code(c).ok_or(format!("The Spectrum has no “{c}”."))?);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let after_name = out.last().is_some_and(|l| l.is_ascii_alphanumeric()) && !t[..t.len() - rest.len()].ends_with(' ');
        if !(after_name && c.is_ascii_alphanumeric()) {
            if let Some((k, n)) = keyword(rest, is_128) {
                while out.last() == Some(&b' ') {
                    out.pop();
                }
                out.push(k);
                rest = rest[n..].strip_prefix(' ').unwrap_or(&rest[n..]);
                remark = k == 0xEA;
                define = if k == 0xCE { 1 } else { define };
                if k == 0xC4 {
                    // BIN takes its digits as they are, but the value goes after them.
                    let d: String = rest.trim_start().chars().take_while(|c| matches!(c, '0' | '1')).collect();
                    out.extend(d.bytes());
                    out.push(0x0E);
                    out.extend(to_number(u32::from_str_radix(&d, 2).unwrap_or(0) as f64));
                    rest = &rest.trim_start()[d.len()..];
                }
                continue;
            }
        }
        if (c.is_ascii_digit() || c == '.') && !after_name {
            let b = rest.as_bytes();
            let mut n = b.iter().take_while(|c| c.is_ascii_digit() || **c == b'.').count();
            if matches!(b.get(n), Some(b'e' | b'E')) {
                let sign = matches!(b.get(n + 1), Some(b'+' | b'-')) as usize;
                let d = b[n + 1 + sign..].iter().take_while(|c| c.is_ascii_digit()).count();
                if d > 0 {
                    n += 1 + sign + d;
                }
            }
            let v: f64 = rest[..n].parse().map_err(|_| format!("“{}” isn’t a number.", &rest[..n]))?;
            out.extend(rest[..n].bytes());
            out.push(0x0E);
            out.extend(to_number(v));
            rest = &rest[n..];
            continue;
        }
        if define == 1 && c == '(' {
            define = 2;
        } else if define == 2 && matches!(c, ',' | ')') {
            if out.last() != Some(&b'(') {
                out.push(0x0E);
                out.extend([0; 5]);
            }
            define = if c == ')' { 0 } else { 2 };
        }
        quoted = c == '"';
        out.push(code(c).ok_or(format!("The Spectrum has no “{c}”."))?);
        rest = &rest[c.len_utf8()..];
    }
    Ok(out)
}

/// A program from text: numbered lines, or else numbered in tens.
pub fn tokenise(t: &str, is_128: bool) -> Result<Vec<u8>, String> {
    let mut lines = std::collections::BTreeMap::new();
    let mut next = 10u32;
    for (i, l) in t.lines().enumerate().filter(|l| !l.1.trim().is_empty()) {
        let l = l.trim();
        let d = l.bytes().take_while(|c| c.is_ascii_digit()).count();
        let n = if d > 0 { l[..d].parse().unwrap_or(0) } else { next };
        if !(1..=9999).contains(&n) {
            return Err(format!("Line {}: line numbers go from 1 to 9999.", i + 1));
        }
        let mut b = tokenise_body(&l[d..], is_128).map_err(|e| format!("Line {n}: {e}"))?;
        b.push(0x0D);
        lines.insert(n, b);
        next = n + 10;
    }
    let mut out = vec![];
    for (n, b) in lines {
        out.extend((n as u16).to_be_bytes());
        out.extend((b.len() as u16).to_le_bytes());
        out.extend(b);
    }
    Ok(out)
}

/// The variables in memory from VARS: `at` is its address.
pub fn variables(m: &[u8], at: u32) -> Vec<Variable> {
    let mut out: Vec<Variable> = vec![];
    let mut i = 0;
    let string = |b: &[u8]| format!("\"{}\"", b.iter().map(|c| if *c >= 0xA5 { format!("{} ", token(*c)) } else if *c < 32 { format!("{{{c}}}") } else { character(*c).to_string() }).collect::<String>());
    while i < m.len() && m[i] != 0x80 && out.len() < 1000 {
        let from = i;
        let letter = ((m[i] & 0x1F) + 0x60) as char;
        let kind = m[i] >> 5;
        i += 1;
        let word = |i: usize| m.get(i..i + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as usize);
        let mut add = |name: String, value: String, kind| out.push(Variable { name, value, address: at + from as u32, kind });
        match kind {
            2 => {
                let n = word(i);
                let Some(b) = m.get(i + 2..i + 2 + n) else { break };
                add(format!("{letter}$"), string(b), "string");
                i += 2 + n;
            }
            3 | 5 | 7 => {
                let mut name = letter.to_string();
                if kind == 5 {
                    while let Some(c) = m.get(i) {
                        i += 1;
                        name.push((c & 0x7F) as char);
                        if c & 0x80 != 0 {
                            break;
                        }
                    }
                }
                let Some(b) = m.get(i..i + 5) else { break };
                let v = show(number(b));
                i += 5;
                if kind == 7 {
                    let Some(b) = m.get(i..i + 13) else { break };
                    add(name, format!("{v} (to {}, step {}, from line {})", show(number(b)), show(number(&b[5..])), word(i + 10)), "loop");
                    i += 13;
                } else {
                    add(name, v, "number");
                }
            }
            4 | 6 => {
                let n = word(i);
                let Some(b) = m.get(i + 2..i + 2 + n).filter(|b| !b.is_empty()) else { break };
                let d = b[0] as usize;
                let sizes: Vec<usize> = (0..d).filter_map(|k| b.get(1 + k * 2..3 + k * 2)).map(|w| u16::from_le_bytes([w[0], w[1]]) as usize).collect();
                let e = b.get(1 + d * 2..).unwrap_or(&[]);
                let shown: Vec<String> = if kind == 4 {
                    e.chunks_exact(5).take(100).map(|v| show(number(v))).collect()
                } else {
                    e.chunks(sizes.last().copied().unwrap_or(1).max(1)).take(100).map(string).collect()
                };
                let more = if kind == 4 { e.len() / 5 } else { e.len() / sizes.last().copied().unwrap_or(1).max(1) } > 100;
                let size = sizes.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(",");
                add(format!("{letter}{}({size})", if kind == 6 { "$" } else { "" }), format!("{}{}", shown.join(", "), if more { "…" } else { "" }), "array");
                i += 2 + n;
            }
            _ => break,
        }
    }
    out
}

/// How a 48K's keyboard types text: keywords have keys of their own, depending on where the cursor is.
/// Each press is a list of codes, as `keys` has them.
pub fn strokes(t: &str, keywords: bool) -> Vec<Vec<u8>> {
    use crate::computer::Family::Spectrum;
    use crate::keys::for_character;
    let key = |c: char| for_character(Spectrum, c).unwrap()[0];
    const CAPS: u8 = 0;
    const SYMBOL: u8 = 0x71;
    /// From 0xE6, NEW: the key each statement's on.
    const STATEMENTS: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
    const ORDER: [&str; 26] = ["NEW", "BORDER", "CONTINUE", "DIM", "REM", "FOR", "GO TO", "GO SUB", "INPUT", "LOAD", "LIST", "LET", "PAUSE", "NEXT", "POKE", "PRINT", "PLOT", "RUN", "SAVE", "RANDOMIZE", "IF", "CLS", "DRAW", "CLEAR", "RETURN", "COPY"];
    const SYMBOLS: [(&str, char); 11] = [("<=", 'q'), ("<>", 'w'), (">=", 'e'), ("AND", 'y'), ("OR", 'u'), ("AT", 'i'), ("STOP", 'a'), ("NOT", 's'), ("STEP", 'd'), ("TO", 'f'), ("THEN", 'g')];
    const EXTENDED: [&str; 26] = ["READ", "BIN", "LPRINT", "DATA", "TAN", "SGN", "ABS", "SQR", "CODE", "VAL", "LEN", "USR", "PI", "INKEY$", "PEEK", "TAB", "SIN", "INT", "RESTORE", "RND", "CHR$", "LLIST", "COS", "EXP", "STR$", "LN"];
    const SHIFTED: [(&str, char); 36] = [
        ("~", 'a'), ("BRIGHT", 'b'), ("PAPER", 'c'), ("\\", 'd'), ("ATN", 'e'), ("{", 'f'), ("}", 'g'), ("CIRCLE", 'h'), ("IN", 'i'), ("VAL$", 'j'), ("SCREEN$", 'k'), ("ATTR", 'l'), ("INVERSE", 'm'), ("OVER", 'n'), ("OUT", 'o'), ("©", 'p'),
        ("ASN", 'q'), ("VERIFY", 'r'), ("|", 's'), ("MERGE", 't'), ("]", 'u'), ("FLASH", 'v'), ("ACS", 'w'), ("INK", 'x'), ("[", 'y'), ("BEEP", 'z'),
        ("DEF FN", '1'), ("FN", '2'), ("LINE", '3'), ("OPEN #", '4'), ("CLOSE #", '5'), ("MOVE", '6'), ("ERASE", '7'), ("POINT", '8'), ("CAT", '9'), ("FORMAT", '0'),
    ];
    let mut out: Vec<Vec<u8>> = vec![];
    let extended = |out: &mut Vec<Vec<u8>>, w: &str| -> bool {
        if let Some(i) = EXTENDED.iter().position(|e| *e == w) {
            out.push(vec![CAPS, SYMBOL]);
            out.push(vec![key(STATEMENTS[i] as char)]);
        } else if let Some((_, c)) = SHIFTED.iter().find(|e| e.0 == w) {
            out.push(vec![CAPS, SYMBOL]);
            out.push(vec![SYMBOL, key(*c)]);
        } else {
            return false;
        }
        true
    };
    // At K, a letter's a whole word: only where a statement starts.
    let (mut start, mut quoted, mut remark) = (true, false, false);
    let mut rest = t;
    let mut last = ' ';
    while let Some(c) = rest.chars().next() {
        if keywords && !quoted && !remark && !(last.is_ascii_alphanumeric() && c.is_ascii_alphanumeric()) {
            if let Some((k, n)) = keyword(rest, false) {
                let w = token(k);
                let mut done = true;
                if let Some(i) = ORDER.iter().position(|o| *o == w) {
                    // (Not where one can go: then it's just letters.)
                    if start { out.push(vec![key(STATEMENTS[i] as char)]) } else { done = false }
                } else if let Some((_, c)) = SYMBOLS.iter().find(|s| s.0 == w) {
                    out.push(vec![SYMBOL, key(*c)]);
                } else {
                    done = extended(&mut out, w);
                }
                if done {
                    start = w == "THEN";
                    remark = w == "REM";
                    // (It brings its own space.)
                    rest = rest[n..].strip_prefix(' ').unwrap_or(&rest[n..]);
                    last = ' ';
                    continue;
                }
            }
        }
        rest = &rest[c.len_utf8()..];
        last = c;
        if let Some(k) = for_character(Spectrum, c) {
            // (Spaces where a statement could start change nothing.)
            if !(c == ' ' && start && keywords) {
                out.push(k);
            }
        } else if !extended(&mut out, c.encode_utf8(&mut [0; 4])) {
            continue;
        }
        match c {
            '\n' => (start, quoted, remark) = (true, false, false),
            '"' if !remark => (quoted, start) = (!quoted, false),
            ':' if !quoted && !remark => start = true,
            '0'..='9' | ' ' if start => {}
            _ => start = false,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_program_comes_back_as_it_went() {
        let p = "10 REM hello: PRINT\n20 FOR n=1 TO 10 STEP 2\n30 PRINT AT n,0;\"Total TO \";n*1.5\n40 NEXT n\n50 DEF FN a(x)=x*x: LET total=FN a(3)\n60 IF total>=9 THEN GO TO 100\n70 LET a$=INKEY$: BEEP 0.1,-5";
        let t = tokenise(p, false).unwrap();
        let l: Vec<String> = list(&t, 0, false).iter().map(|l| format!("{} {}", l.number, l.text)).collect();
        assert_eq!(l.join("\n").replace("  ", " "), p);
        assert_eq!(tokenise(&l.join("\n"), false).unwrap(), t);
    }
    #[test]
    fn numbers() {
        for v in [0.0, 1.0, -1.0, 65535.0, 65536.0, 0.5, -0.1, 1e10, 3.141592653, 1e-9] {
            assert!((number(&to_number(v)) - v).abs() <= v.abs() * 1e-9, "{v}");
        }
        // PI, as the ROM has it.
        assert_eq!(to_number(std::f64::consts::PI), [0x82, 0x49, 0x0F, 0xDA, 0xA2]);
        assert_eq!((show(0.5), show(100.0), show(1e10), show(-0.1)), ("0.5".into(), "100".into(), "1E+10".into(), "-0.1".into()));
    }
}
