//! 68000 instructions as text, in Motorola's way of writing them.

use crate::disasm::Instruction;

const CC: [&str; 16] = ["t", "f", "hi", "ls", "cc", "cs", "ne", "eq", "vc", "vs", "pl", "mi", "ge", "lt", "gt", "le"];
const SIZE: [&str; 3] = ["b", "w", "l"];

struct Reader<'a> {
    word: &'a dyn Fn(u32) -> u16,
    name: &'a dyn Fn(u32) -> Option<String>,
    at: u32,
    /// Where it goes, if it says.
    target: Option<u32>,
}
impl Reader<'_> {
    fn next(&mut self) -> u16 {
        let w = (self.word)(self.at);
        self.at = self.at.wrapping_add(2);
        w
    }
    fn long(&mut self) -> u32 {
        (self.next() as u32) << 16 | self.next() as u32
    }
    /// An address, by its name if it has one.
    fn place(&self, a: u32) -> String {
        (self.name)(a & 0xF_FFFF).unwrap_or_else(|| format!("${a:X}"))
    }
    fn immediate(&mut self, size: usize) -> String {
        let v = match size {
            0 => self.next() as u32 & 0xFF,
            1 => self.next() as u32,
            _ => self.long(),
        };
        format!("#{}", number(v))
    }
    fn ea(&mut self, mode: u16, r: u16, size: usize) -> Option<String> {
        Some(match mode {
            0 => format!("d{r}"),
            1 => format!("a{r}"),
            2 => format!("(a{r})"),
            3 => format!("(a{r})+"),
            4 => format!("-(a{r})"),
            5 => format!("{}(a{r})", signed(self.next() as i16 as i32)),
            6 => {
                let (d, x) = self.index()?;
                format!("{d}(a{r},{x})")
            }
            _ => match r {
                0 => {
                    let a = self.next() as i16 as i32 as u32;
                    self.target = Some(a);
                    format!("{}.w", self.place(a))
                }
                1 => {
                    let a = self.long();
                    self.target = Some(a);
                    self.place(a)
                }
                2 => {
                    let a = self.at.wrapping_add(self.next() as i16 as u32);
                    self.target = Some(a);
                    format!("{}(pc)", self.place(a))
                }
                3 => {
                    let from = self.at;
                    let (_, x) = self.index()?;
                    let a = from.wrapping_add((self.word)(from) as i8 as u32);
                    format!("{}(pc,{x})", self.place(a))
                }
                4 => self.immediate(size),
                _ => return None,
            },
        })
    }
    fn index(&mut self) -> Option<(String, String)> {
        let x = self.next();
        // (The 68020's longer ones aren't the 68008's.)
        (x & 0x700 == 0).then(|| (signed(x as i8 as i32), format!("{}{}.{}", if x & 0x8000 != 0 { "a" } else { "d" }, x >> 12 & 7, if x & 0x800 != 0 { "l" } else { "w" })))
    }
}
fn number(v: u32) -> String {
    if v < 10 { v.to_string() } else { format!("${v:X}") }
}
fn signed(v: i32) -> String {
    if v < 0 { format!("-{}", number(v.unsigned_abs())) } else { number(v as u32) }
}
/// Registers for MOVEM, d0 from bit 0.
fn list(m: u16) -> String {
    let mut out = vec![];
    for (k, half) in [("d", m & 0xFF), ("a", m >> 8)] {
        let mut i = 0;
        while i < 8 {
            if half >> i & 1 != 0 {
                let from = i;
                while i < 7 && half >> (i + 1) & 1 != 0 {
                    i += 1;
                }
                out.push(if i == from { format!("{k}{from}") } else { format!("{k}{from}-{k}{i}") });
            }
            i += 1;
        }
    }
    if out.is_empty() { "#0".into() } else { out.join("/") }
}

/// Sorts of addressing: which modes an instruction can use, a bit for each, then 7's from bit 7.
const ALL: u16 = 0xFFF;
const DATA: u16 = ALL & !2;
const ALTERABLE: u16 = 0x1FF;
const DATA_ALTERABLE: u16 = ALTERABLE & !2;
const MEMORY_ALTERABLE: u16 = DATA_ALTERABLE & !1;
const CONTROL: u16 = 0x7E4;
fn can(which: u16, mode: u16, r: u16) -> bool {
    which >> (if mode < 7 { mode } else { 7 + r }) & 1 != 0
}

pub fn instruction(at: u32, word: &dyn Fn(u32) -> u16, name: &dyn Fn(u32) -> Option<String>) -> Instruction {
    let mut r = Reader { word, name, at, target: None };
    let op = r.next();
    let text = decode(op, &mut r).unwrap_or_else(|| {
        (r.at, r.target) = (at.wrapping_add(2), None);
        format!("dc.w ${op:04X}")
    });
    let n = r.at.wrapping_sub(at);
    let bytes = (0..n).step_by(2).flat_map(|i| word(at.wrapping_add(i)).to_be_bytes()).collect();
    let m = text.split(' ').next().unwrap_or("");
    let is_call = m.starts_with("bsr") || m == "jsr" || m == "trap" || m.starts_with("db") || m == "stop";
    if m == "trap" {
        let v = 0x80 + 4 * (op as u32 & 15);
        r.target = Some((word(v) as u32) << 16 | word(v + 2) as u32);
    } else if !(op >> 12 == 6 || m.starts_with("db") || m == "jsr" || m == "jmp") {
        r.target = None;
    }
    Instruction { text, bytes, target: r.target.map(|t| t & 0xF_FFFF), is_call }
}

fn decode(op: u16, r: &mut Reader) -> Option<String> {
    let (mode, reg) = (op >> 3 & 7, op & 7);
    let high = op >> 9 & 7;
    let size = (op >> 6 & 3) as usize;
    let ea = |r: &mut Reader, which: u16, size: usize| if can(which, mode, reg) { r.ea(mode, reg, size) } else { None };
    Some(match op >> 12 {
        0 => {
            if op & 0x138 == 0x108 {
                // MOVEP
                let d = signed(r.next() as i16 as i32);
                let s = if op & 0x40 != 0 { "l" } else { "w" };
                return Some(if op & 0x80 != 0 { format!("movep.{s} d{high},{d}(a{reg})") } else { format!("movep.{s} {d}(a{reg}),d{high}") });
            }
            if op & 0x100 != 0 || high == 4 {
                let bit = if op & 0x100 != 0 {
                    format!("d{high}")
                } else {
                    format!("#{}", r.next() & if mode == 0 { 31 } else { 7 })
                };
                let m = ["btst", "bchg", "bclr", "bset"][size];
                // (BTST can look at anything.)
                let e = ea(r, if size > 0 { DATA_ALTERABLE } else if op & 0x100 != 0 { DATA } else { DATA & !0x800 }, 0)?;
                return Some(format!("{m} {bit},{e}"));
            }
            let m = ["ori", "andi", "subi", "addi", "", "eori", "cmpi", ""][high as usize];
            if m.is_empty() || size == 3 {
                return None;
            }
            let v = r.immediate(size);
            if op & 0x3F == 0x3C && matches!(high, 0 | 1 | 5) && size < 2 {
                return Some(format!("{m} {v},{}", ["ccr", "sr"][size]));
            }
            format!("{m}.{} {v},{}", SIZE[size], ea(r, DATA_ALTERABLE, size)?)
        }
        1..=3 => {
            let size = [0, 0, 2, 1][op as usize >> 12];
            let from = ea(r, if size == 0 { DATA } else { ALL }, size)?;
            let to = op >> 6 & 7;
            if to == 1 {
                return (size > 0).then(|| format!("movea.{} {from},a{high}", SIZE[size]));
            }
            if !can(DATA_ALTERABLE, to, high) {
                return None;
            }
            let to = r.ea(to, high, size)?;
            format!("move.{} {from},{to}", SIZE[size])
        }
        4 => return four(op, r),
        5 => {
            if size == 3 {
                if mode == 1 {
                    let a = r.at.wrapping_add(r.next() as i16 as u32);
                    r.target = Some(a);
                    let c = op as usize >> 8 & 15;
                    return Some(format!("db{} d{reg},{}", if c == 1 { "ra" } else { CC[c] }, r.place(a)));
                }
                return Some(format!("s{} {}", CC[op as usize >> 8 & 15], ea(r, DATA_ALTERABLE, 0)?));
            }
            if mode == 1 && size == 0 {
                return None;
            }
            format!("{}.{} #{},{}", if op & 0x100 != 0 { "subq" } else { "addq" }, SIZE[size], if high == 0 { 8 } else { high }, ea(r, ALTERABLE, size)?)
        }
        6 => {
            let from = r.at;
            let (d, s) = match op as u8 {
                0 => (r.next() as i16 as u32, "w"),
                b => (b as i8 as u32, "s"),
            };
            let a = from.wrapping_add(d);
            r.target = Some(a);
            let m = match op >> 8 & 15 {
                0 => "ra",
                1 => "sr",
                c => CC[c as usize],
            };
            format!("b{m}.{s} {}", r.place(a))
        }
        7 if op & 0x100 == 0 => format!("moveq #{},d{high}", signed(op as i8 as i32)),
        7 => return None,
        8 | 12 => {
            let and = op >> 12 == 12;
            if size == 3 {
                let m = [["divu", "divs"], ["mulu", "muls"]][and as usize][op as usize >> 8 & 1];
                return Some(format!("{m} {},d{high}", ea(r, DATA, 1)?));
            }
            if op & 0x130 == 0x100 {
                let pair = |k: &str| if op & 8 != 0 { format!("{k} -(a{reg}),-(a{high})") } else { format!("{k} d{reg},d{high}") };
                match (and, size) {
                    (false, 0) => return Some(pair("sbcd")),
                    (true, 0) => return Some(pair("abcd")),
                    (true, 1) => return Some(if op & 8 != 0 { format!("exg a{high},a{reg}") } else { format!("exg d{high},d{reg}") }),
                    (true, 2) if op & 8 != 0 => return Some(format!("exg d{high},a{reg}")),
                    _ => return None,
                }
            }
            let m = if and { "and" } else { "or" };
            if op & 0x100 != 0 {
                format!("{m}.{} d{high},{}", SIZE[size], ea(r, MEMORY_ALTERABLE, size)?)
            } else {
                format!("{m}.{} {},d{high}", SIZE[size], ea(r, DATA, size)?)
            }
        }
        9 | 13 => {
            let m = if op >> 12 == 9 { "sub" } else { "add" };
            if size == 3 {
                let s = 1 + (op as usize >> 8 & 1);
                return Some(format!("{m}a.{} {},a{high}", SIZE[s], ea(r, ALL, s)?));
            }
            if op & 0x130 == 0x100 {
                return Some(if op & 8 != 0 { format!("{m}x.{} -(a{reg}),-(a{high})", SIZE[size]) } else { format!("{m}x.{} d{reg},d{high}", SIZE[size]) });
            }
            if op & 0x100 != 0 {
                format!("{m}.{} d{high},{}", SIZE[size], ea(r, MEMORY_ALTERABLE, size)?)
            } else {
                format!("{m}.{} {},d{high}", SIZE[size], ea(r, if size == 0 { DATA } else { ALL }, size)?)
            }
        }
        11 => {
            if size == 3 {
                let s = 1 + (op as usize >> 8 & 1);
                return Some(format!("cmpa.{} {},a{high}", SIZE[s], ea(r, ALL, s)?));
            }
            if op & 0x138 == 0x108 {
                return Some(format!("cmpm.{} (a{reg})+,(a{high})+", SIZE[size]));
            }
            if op & 0x100 != 0 {
                format!("eor.{} d{high},{}", SIZE[size], ea(r, DATA_ALTERABLE, size)?)
            } else {
                format!("cmp.{} {},d{high}", SIZE[size], ea(r, if size == 0 { DATA } else { ALL }, size)?)
            }
        }
        14 => {
            let way = if op & 0x100 != 0 { "l" } else { "r" };
            const KIND: [&str; 4] = ["as", "ls", "rox", "ro"];
            if size == 3 {
                if op & 0x800 != 0 {
                    return None;
                }
                return Some(format!("{}{way}.w {}", KIND[high as usize & 3], ea(r, MEMORY_ALTERABLE, 1)?));
            }
            let by = if op & 0x20 != 0 { format!("d{high}") } else { format!("#{}", if high == 0 { 8 } else { high }) };
            format!("{}{way}.{} {by},d{reg}", KIND[op as usize >> 3 & 3], SIZE[size])
        }
        _ => return None,
    })
}

/// The 4000s: everything that fitted nowhere else.
fn four(op: u16, r: &mut Reader) -> Option<String> {
    let (mode, reg) = (op >> 3 & 7, op & 7);
    let size = (op >> 6 & 3) as usize;
    let ea = |r: &mut Reader, which: u16, size: usize| if can(which, mode, reg) { r.ea(mode, reg, size) } else { None };
    if op & 0x1C0 == 0x1C0 {
        return Some(format!("lea {},a{}", ea(r, CONTROL, 2)?, op >> 9 & 7));
    }
    if op & 0x1C0 == 0x180 {
        return Some(format!("chk {},d{}", ea(r, DATA, 1)?, op >> 9 & 7));
    }
    if op & 0x100 != 0 {
        return None;
    }
    let one = |r: &mut Reader, m: &str| Some(format!("{m}.{} {}", SIZE[size], ea(r, DATA_ALTERABLE, size)?));
    match op >> 8 & 15 {
        0 if size == 3 => Some(format!("move sr,{}", ea(r, DATA_ALTERABLE, 1)?)),
        0 => one(r, "negx"),
        2 if size < 3 => one(r, "clr"),
        4 if size == 3 => Some(format!("move {},ccr", ea(r, DATA, 1)?)),
        4 => one(r, "neg"),
        6 if size == 3 => Some(format!("move {},sr", ea(r, DATA, 1)?)),
        6 => one(r, "not"),
        8 => match (size, mode) {
            (0, _) => Some(format!("nbcd {}", ea(r, DATA_ALTERABLE, 0)?)),
            (1, 0) => Some(format!("swap d{reg}")),
            (1, _) => Some(format!("pea {}", ea(r, CONTROL, 2)?)),
            (_, 0) => Some(format!("ext.{} d{reg}", SIZE[size - 1])),
            _ => {
                let mut m = r.next();
                if mode == 4 {
                    m = m.reverse_bits();
                }
                Some(format!("movem.{} {},{}", SIZE[size - 1], list(m), ea(r, CONTROL & 0x1FF | 0x10, 2)?))
            }
        },
        10 if op == 0x4AFC => Some("illegal".into()),
        10 if size == 3 => Some(format!("tas {}", ea(r, DATA_ALTERABLE, 0)?)),
        10 => one(r, "tst"),
        12 if size >= 2 => {
            let m = r.next();
            Some(format!("movem.{} {},{}", SIZE[size - 1], ea(r, CONTROL | 8, 2)?, list(m)))
        }
        14 => match (size, mode) {
            (1, 0 | 1) => Some(format!("trap #{}", op & 15)),
            (1, 2) => Some(format!("link a{reg},#{}", signed(r.next() as i16 as i32))),
            (1, 3) => Some(format!("unlk a{reg}")),
            (1, 4) => Some(format!("move a{reg},usp")),
            (1, 5) => Some(format!("move usp,a{reg}")),
            (1, 6) => match reg {
                0 => Some("reset".into()),
                1 => Some("nop".into()),
                2 => Some(format!("stop {}", r.immediate(1))),
                3 => Some("rte".into()),
                5 => Some("rts".into()),
                6 => Some("trapv".into()),
                7 => Some("rtr".into()),
                _ => None,
            },
            (2, _) => Some(format!("jsr {}", ea(r, CONTROL, 0)?)),
            (3, _) => Some(format!("jmp {}", ea(r, CONTROL, 0)?)),
            _ => None,
        },
        _ => None,
    }
}
