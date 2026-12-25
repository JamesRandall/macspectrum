//! The Z80 against ZEXALL, and (with SST_DIR set to the `v1` folder of
//! github.com/SingleStepTests/z80) a thousand cases of every instruction.

use sinclair_core::z80::{Bus, Z80, A, B, C, D, E, H, L};
use serde_json::Value;

struct Flat {
    ram: Vec<u8>,
    t: u64,
    ports: Vec<(u16, u8, bool)>,
    at: usize,
    bad: bool,
}
impl Flat {
    fn new() -> Flat {
        Flat { ram: vec![0; 65536], t: 0, ports: vec![], at: 0, bad: false }
    }
}
impl Bus for Flat {
    fn fetch(&mut self, a: u16) -> u8 {
        self.t += 4;
        self.ram[a as usize]
    }
    fn read(&mut self, a: u16) -> u8 {
        self.t += 3;
        self.ram[a as usize]
    }
    fn write(&mut self, a: u16, v: u8) {
        self.t += 3;
        self.ram[a as usize] = v;
    }
    fn input(&mut self, port: u16) -> u8 {
        self.t += 4;
        let p = self.ports.get(self.at).copied().unwrap_or((0, 0, false));
        self.at += 1;
        self.bad |= p.0 != port || p.2;
        p.1
    }
    fn output(&mut self, port: u16, v: u8) {
        self.t += 4;
        let p = self.ports.get(self.at).copied().unwrap_or((0, 0, false));
        self.at += 1;
        self.bad |= p != (port, v, true);
    }
    fn acknowledge(&mut self) -> u8 {
        self.t += 7;
        0xFF
    }
    fn idle(&mut self, _: u16, t: u32) {
        self.t += t as u64;
    }
    fn interrupting(&self) -> bool {
        false
    }
}

/// Runs ZEXALL with only some of its tests: its table of them is at $13A.
fn zex(tests: &[u16]) -> String {
    let mut b = Flat::new();
    let com = include_bytes!("data/zexall.com");
    b.ram[0x100..0x100 + com.len()].copy_from_slice(com);
    for (i, t) in tests.iter().chain(&[0]).enumerate() {
        b.ram[TABLE + i * 2..][..2].copy_from_slice(&t.to_le_bytes());
    }
    b.ram[6..8].copy_from_slice(&[0, 0xF0]);
    b.ram[5] = 0xC9;
    let mut c = Z80 { pc: 0x100, sp: 0xF000, ..Z80::default() };
    let mut out = String::new();
    while c.pc != 0 {
        if c.pc == 5 {
            if c.r[C] == 2 {
                out.push(c.r[E] as char);
            } else {
                let mut a = c.de() as usize;
                while b.ram[a] != b'$' {
                    out.push(b.ram[a] as char);
                    a += 1;
                }
            }
        }
        c.step(&mut b);
    }
    out
}
const TABLE: usize = 0x13A;

#[test]
fn zexall() {
    let com = include_bytes!("data/zexall.com");
    let tests: Vec<u16> = com[TABLE - 0x100..].chunks(2).map(|w| u16::from_le_bytes([w[0], w[1]])).take_while(|w| *w != 0).collect();
    assert_eq!(tests.len(), 67);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let passed = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while let Some(t) = tests.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let out = zex(&[*t]);
                    assert!(out.contains("Tests complete") && out.contains("OK") && !out.contains("ERROR"), "{out}");
                    passed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
            });
        }
    });
    assert_eq!(passed.into_inner(), tests.len());
}

fn n(v: &Value, k: &str) -> u16 {
    v[k].as_u64().unwrap_or_else(|| panic!("no {k}")) as u16
}

fn cpu(v: &Value) -> Z80 {
    let mut c = Z80 { ix: n(v, "ix"), iy: n(v, "iy"), sp: n(v, "sp"), pc: n(v, "pc"), wz: n(v, "wz"), i: n(v, "i") as u8, refresh: n(v, "r") as u8, ..Z80::default() };
    (c.iff1, c.iff2, c.im, c.q) = (n(v, "iff1") != 0, n(v, "iff2") != 0, n(v, "im") as u8, n(v, "q") as u8);
    for (i, k) in [(A, "a"), (sinclair_core::z80::F, "f"), (B, "b"), (C, "c"), (D, "d"), (E, "e"), (H, "h"), (L, "l")] {
        c.r[i] = n(v, k) as u8;
    }
    for (high, k) in [(A, "af_"), (B, "bc_"), (D, "de_"), (H, "hl_")] {
        let low = if high == A { sinclair_core::z80::F } else { high + 1 };
        (c.alt[high], c.alt[low]) = ((n(v, k) >> 8) as u8, n(v, k) as u8);
    }
    c
}

#[test]
fn single_steps() {
    let Ok(dir) = std::env::var("SST_DIR") else { return };
    let mut failed = vec![];
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    files.sort();
    let queue = std::sync::Mutex::new(files);
    let bad = std::sync::Mutex::new(&mut failed);
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            s.spawn(|| {
                let mut b = Flat::new();
                loop {
                    let Some(f) = queue.lock().unwrap().pop() else { break };
                    let tests: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
                    let mut wrong = 0;
                    let mut first = String::new();
                    for t in tests.as_array().unwrap() {
                        let (from, to) = (&t["initial"], &t["final"]);
                        b.ram.fill(0);
                        for m in from["ram"].as_array().unwrap() {
                            b.ram[m[0].as_u64().unwrap() as usize] = m[1].as_u64().unwrap() as u8;
                        }
                        b.ports = t["ports"].as_array().map_or(vec![], |l| l.iter().map(|p| (p[0].as_u64().unwrap() as u16, p[1].as_u64().unwrap() as u8, p[2] == "w")).collect());
                        (b.t, b.at, b.bad) = (0, 0, false);
                        let mut c = cpu(from);
                        c.step(&mut b);
                        let mut want = cpu(to);
                        let want_q = want.q;
                        (want.halted, want.ei, want.ld_a_ir, want.instructions, want.q) = (c.halted, c.ei, c.ld_a_ir, c.instructions, c.q);
                        let ram = to["ram"].as_array().unwrap().iter().all(|m| b.ram[m[0].as_u64().unwrap() as usize] as u64 == m[1].as_u64().unwrap());
                        let time = b.t as usize == t["cycles"].as_array().unwrap().len();
                        if c != want || !ram || !time || b.bad || c.q != want_q {
                            wrong += 1;
                            if first.is_empty() {
                                first = format!("{} ram {ram} time {time} ports {} q {}/{want_q}\n  got  {c:?}\n  want {want:?}", t["name"], !b.bad, c.q);
                            }
                        }
                    }
                    if wrong > 0 {
                        bad.lock().unwrap().push(format!("{} {wrong}: {first}", f.file_name().unwrap().to_string_lossy()));
                    }
                }
            });
        }
    });
    failed.sort();
    assert!(failed.is_empty(), "{} instructions\n{}", failed.len(), failed.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}
