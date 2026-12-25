//! Expressions, as in breakpoint conditions, log points and "go to".
//!
//! Numbers (`42`, `&2A`, `#2A`, `$2A`, `0x2A`, `2Ah`, `&X101`, `%101`), registers (`a`, `hl`, `bc'`), symbols,
//! C's operators, and memory: `[a]` a byte, `w[a]` a word. `$` alone is where the program is.

/// What names and memory mean where an expression's being worked out.
pub trait Scope {
    fn name(&self, n: &str) -> Option<i64>;
    fn read(&self, a: u32, bytes: u32) -> u32;
}

pub fn eval(text: &str, scope: &dyn Scope) -> Result<i64, String> {
    let mut p = Parser { s: text.as_bytes(), at: 0, scope, live: true, depth: 0 };
    let v = p.binary(0)?;
    p.space();
    if p.at < p.s.len() {
        return Err(format!("Didn’t expect “{}”.", String::from_utf8_lossy(&p.s[p.at..])));
    }
    Ok(v)
}

/// Fills in a log point's `{expressions}`. `{hl:x}` is hex, `:d` signed decimal, `:c` a character, `:s` the string there.
pub fn format(text: &str, scope: &dyn Scope) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        out += &rest[..i];
        let Some(end) = rest[i..].find('}') else { break };
        let inner = &rest[i + 1..i + end];
        let (e, how) = match inner.rsplit_once(':') {
            Some((e, h)) if matches!(h, "x" | "d" | "c" | "s" | "b") => (e, h),
            _ => (inner, ""),
        };
        match eval(e, scope) {
            Ok(v) => out += &match how {
                "d" => (if v > 0x7FFF && v < 0x10000 { v as i32 - 0x10000 } else { v as i32 }).to_string(),
                "c" => char::from(v as u8).to_string(),
                "b" => format!("{:b}", v as u32),
                "s" => (0..256).map(|i| scope.read((v as u32).wrapping_add(i), 1) as u8).take_while(|&c| c != 0).map(char::from).collect(),
                "x" => format!("${:X}", v as u32),
                _ if (-255..=255).contains(&(v as i32)) => (v as i32).to_string(),
                _ => format!("${:04X}", v as u32),
            },
            Err(_) => out += &format!("{{{inner}?}}"),
        }
        rest = &rest[i + end + 1..];
    }
    out + rest
}

struct Parser<'a> {
    s: &'a [u8],
    at: usize,
    scope: &'a dyn Scope,
    /// Not on the far side of a decided && or ||.
    live: bool,
    depth: u32,
}

const OPS: [(&str, u8); 18] = [
    ("||", 1), ("&&", 2), ("==", 6), ("!=", 6), ("<<", 8), (">>", 8), ("<=", 7), (">=", 7), ("|", 3), ("^", 4), ("&", 5),
    ("<", 7), (">", 7), ("+", 9), ("-", 9), ("*", 10), ("/", 10), ("%", 10),
];

impl Parser<'_> {
    fn space(&mut self) {
        while self.s.get(self.at).is_some_and(|c| c.is_ascii_whitespace()) {
            self.at += 1;
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.space();
        let yes = self.s.get(self.at) == Some(&c);
        self.at += yes as usize;
        yes
    }
    fn need(&mut self, c: u8) -> Result<(), String> {
        if self.eat(c) { Ok(()) } else { Err(format!("There’s a “{}” missing.", c as char)) }
    }

    fn binary(&mut self, min: u8) -> Result<i64, String> {
        self.depth += 1;
        if self.depth > 100 {
            return Err("That’s too deeply nested.".into());
        }
        let mut a = self.unary()?;
        loop {
            self.space();
            let Some(&(op, p)) = OPS.iter().find(|(o, _)| self.s[self.at..].starts_with(o.as_bytes())) else { break };
            if p <= min {
                break;
            }
            self.at += op.len();
            let was = self.live;
            self.live &= !(op == "&&" && a == 0 || op == "||" && a != 0);
            let b = self.binary(p)?;
            self.live = was;
            let (x, y) = (a as i32, b as i32);
            let (ux, uy) = (a as u32, b as u32);
            a = match op {
                "||" => (a != 0 || b != 0) as i64,
                "&&" => (a != 0 && b != 0) as i64,
                "==" => (ux == uy) as i64,
                "!=" => (ux != uy) as i64,
                // (Registers are unsigned; a negative number written out makes a comparison signed.)
                "<" => (if a < 0 || b < 0 { x < y } else { ux < uy }) as i64,
                ">" => (if a < 0 || b < 0 { x > y } else { ux > uy }) as i64,
                "<=" => (if a < 0 || b < 0 { x <= y } else { ux <= uy }) as i64,
                ">=" => (if a < 0 || b < 0 { x >= y } else { ux >= uy }) as i64,
                "|" => (ux | uy) as i64,
                "^" => (ux ^ uy) as i64,
                "&" => (ux & uy) as i64,
                "<<" => ux.checked_shl(uy).unwrap_or(0) as i64,
                ">>" => ux.checked_shr(uy).unwrap_or(0) as i64,
                "+" => ux.wrapping_add(uy) as i64,
                "-" => ux.wrapping_sub(uy) as i64,
                "*" => ux.wrapping_mul(uy) as i64,
                _ if uy == 0 => {
                    if self.live {
                        return Err("That divides by zero.".into());
                    }
                    0
                }
                "/" => (ux / uy) as i64,
                _ => (ux % uy) as i64,
            };
        }
        self.depth -= 1;
        Ok(a)
    }

    fn unary(&mut self) -> Result<i64, String> {
        self.space();
        self.depth += 1;
        if self.depth > 100 {
            return Err("That’s too deeply nested.".into());
        }
        let v = match self.s.get(self.at) {
            Some(b'-') => {
                self.at += 1;
                -(self.unary()? as i32 as i64)
            }
            Some(b'~') => {
                self.at += 1;
                !(self.unary()? as u32) as i64
            }
            Some(b'!') => {
                self.at += 1;
                (self.unary()? == 0) as i64
            }
            Some(b'(') => {
                self.at += 1;
                let v = self.binary(0)?;
                self.need(b')')?;
                v
            }
            Some(b'[') => self.memory(1)?,
            Some(b'&' | b'#' | b'$' | b'%') => self.prefixed()?,
            Some(b'"') if self.s.get(self.at + 2) == Some(&b'"') => {
                self.at += 3;
                self.s[self.at - 2] as i64
            }
            Some(b'\'') if self.s.get(self.at + 2) == Some(&b'\'') => {
                self.at += 3;
                self.s[self.at - 2] as i64
            }
            Some(c) if c.is_ascii_alphanumeric() || b"_.@".contains(c) => self.word()?,
            Some(&c) => return Err(format!("Didn’t expect “{}”.", c as char)),
            None => return Err("Something’s missing at the end.".into()),
        };
        self.depth -= 1;
        Ok(v)
    }

    fn memory(&mut self, bytes: u32) -> Result<i64, String> {
        self.need(b'[')?;
        let a = self.binary(0)?;
        self.need(b']')?;
        Ok(self.scope.read(a as u32, bytes) as i64)
    }

    /// &, # and $ before hex; &X and % before binary.
    fn prefixed(&mut self) -> Result<i64, String> {
        let c = self.s[self.at];
        self.at += 1;
        let mut radix = if c == b'%' { 2 } else { 16 };
        if c == b'&' {
            match self.s.get(self.at) {
                Some(b'X' | b'x') => (radix, self.at) = (2, self.at + 1),
                Some(b'H' | b'h') => self.at += 1,
                _ => {}
            }
        }
        let from = self.at;
        while self.s.get(self.at).is_some_and(|c| (*c as char).is_digit(radix)) {
            self.at += 1;
        }
        if self.at == from {
            if c == b'$' {
                return self.scope.name("$").ok_or("“$” means nothing here.".into());
            }
            return Err(format!("There should be a number after the “{}”.", c as char));
        }
        let w = std::str::from_utf8(&self.s[from..self.at]).unwrap();
        u32::from_str_radix(w, radix).map(i64::from).map_err(|_| "That number’s too big.".into())
    }

    fn word(&mut self) -> Result<i64, String> {
        let from = self.at;
        while self.s.get(self.at).is_some_and(|c| c.is_ascii_alphanumeric() || b"_.@".contains(c)) {
            self.at += 1;
        }
        let w = std::str::from_utf8(&self.s[from..self.at]).map_err(|_| "That isn’t plain text.")?;
        if self.s.get(self.at) == Some(&b'[') {
            match w {
                "b" => return self.memory(1),
                "w" => return self.memory(2),
                _ => {}
            }
        }
        if let Some(v) = number(w) {
            return Ok(v);
        }
        // The other registers.
        if self.s.get(self.at) == Some(&b'\'') {
            if let Some(v) = self.scope.name(&format!("{w}'")) {
                self.at += 1;
                return Ok(v);
            }
        }
        // (BB5A is plainly an address.)
        let bare = || if w.len() == 4 { u32::from_str_radix(w, 16).ok().map(i64::from) } else { None };
        self.scope.name(w).or_else(bare).ok_or(format!("There’s no register or symbol called “{w}”."))
    }
}

pub fn number(w: &str) -> Option<i64> {
    let hex = |s: &str| if s.is_empty() || s.starts_with('+') { None } else { u32::from_str_radix(s, 16).ok().map(i64::from) };
    if let Some(h) = w.strip_prefix("0x").or(w.strip_prefix("0X")) {
        return hex(h);
    }
    if let Some(b) = w.strip_prefix("0b") {
        return u32::from_str_radix(b, 2).ok().map(i64::from);
    }
    if !w.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    if let Some(h) = w.strip_suffix(['h', 'H']) {
        return hex(h);
    }
    w.parse::<u32>().ok().map(i64::from)
}


#[cfg(test)]
mod tests {
    use super::*;
    struct S;
    impl Scope for S {
        fn name(&self, n: &str) -> Option<i64> {
            match n { "a" => Some(5), "main" => Some(0x8000), "$" => Some(0x4000), "hl'" => Some(9), "b" => Some(7), _ => None }
        }
        fn read(&self, a: u32, bytes: u32) -> u32 { a + bytes }
    }
    #[test]
    fn works() {
        for (e, v) in [
            ("1+2*3", 7), ("(1+2)*3", 9), ("a == 5 && a != 4", 1), ("main + 4", 0x8004), ("[&10]", 0x11), ("w[1+1]", 4), ("b", 7), ("BB5A", 0xBB5A), ("10h", 16), ("0BB5Ah", 0xBB5A),
            ("0 && 1/0", 0), ("10 - 2 - 3", 5), ("-1 < 0", 1), ("~0", 0xFFFF_FFFF), ("1 << 4 | 1", 17), ("'A'", 65), ("&FF & &0F", 15), ("#10", 16), ("$10+$", 0x4010), ("%101", 5), ("&X11", 3), ("7 % 4", 3), ("hl' + 1", 10),
        ] {
            assert_eq!(eval(e, &S), Ok(v), "{e}");
        }
        for e in ["", "1+", "(1", "nope", "1/0", "1 2", "[1", "&", "#G"] {
            assert!(eval(e, &S).is_err(), "{e}");
        }
        assert_eq!(format("x={a} m={main:x} {what}", &S), "x=5 m=$8000 {what?}");
    }
}
