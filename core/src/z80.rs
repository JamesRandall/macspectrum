//! The Z80, a machine cycle at a time. The bus keeps the time, so each
//! machine's contention and wait states come out of where each access falls.

use crate::sync_fields;

pub trait Bus {
    /// An opcode fetch: 4 T states.
    fn fetch(&mut self, a: u16) -> u8;
    /// 3 T states.
    fn read(&mut self, a: u16) -> u8;
    fn write(&mut self, a: u16, v: u8);
    /// 4 T states, with the one the Z80 adds.
    fn input(&mut self, port: u16) -> u8;
    fn output(&mut self, port: u16, v: u8);
    /// An interrupt's acknowledged (7 T states): what's on the data bus.
    fn acknowledge(&mut self) -> u8;
    /// Time inside the CPU, with this address left on the bus: the Spectrum's ULA can still hold it up.
    fn idle(&mut self, a: u16, t: u32);
    /// The refresh half of an opcode fetch has just had this address on the bus.
    #[inline(always)]
    fn refresh(&mut self, _ir: u16) {}
    /// A non-maskable interrupt's waiting. Asking takes it.
    #[inline(always)]
    fn take_nmi(&mut self) -> bool {
        false
    }
    /// RETN or RETI has run.
    #[inline(always)]
    fn returned(&mut self) {}
    fn interrupting(&self) -> bool;
}

pub const SF: u8 = 0x80;
pub const ZF: u8 = 0x40;
pub const YF: u8 = 0x20;
pub const HF: u8 = 0x10;
pub const XF: u8 = 0x08;
pub const PF: u8 = 0x04;
pub const NF: u8 = 0x02;
pub const CF: u8 = 0x01;
const XY: u8 = XF | YF;

// As opcodes number them, with F where (HL) would be.
pub const B: usize = 0;
pub const C: usize = 1;
pub const D: usize = 2;
pub const E: usize = 3;
pub const H: usize = 4;
pub const L: usize = 5;
pub const F: usize = 6;
pub const A: usize = 7;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Z80 {
    pub r: [u8; 8],
    /// The other set, in the same order.
    pub alt: [u8; 8],
    pub ix: u16,
    pub iy: u16,
    pub sp: u16,
    pub pc: u16,
    /// The internal address latch, which shows in a few flags.
    pub wz: u16,
    pub i: u8,
    pub refresh: u8,
    pub iff1: bool,
    pub iff2: bool,
    pub im: u8,
    pub halted: bool,
    /// EI was the last instruction: no interrupt until after the next.
    pub ei: bool,
    /// LD A,I or LD A,R was, which an interrupt spoils.
    pub ld_a_ir: bool,
    /// The flags, if the last instruction set them.
    pub q: u8,
    pub interrupts: u64,
    pub instructions: u64,
}
sync_fields!(Z80 { r, alt, ix, iy, sp, pc, wz, i, refresh, iff1, iff2, im, halted, ei, ld_a_ir, q, interrupts, instructions });

/// Which register HL is just now.
#[derive(Clone, Copy, PartialEq)]
enum Ix {
    Hl,
    Ix,
    Iy,
}

fn parity(v: u8) -> u8 {
    if v.count_ones() & 1 == 0 { PF } else { 0 }
}
fn sz(v: u8) -> u8 {
    v & (SF | XY) | if v == 0 { ZF } else { 0 }
}
fn szp(v: u8) -> u8 {
    sz(v) | parity(v)
}
fn word(l: u8, h: u8) -> u16 {
    u16::from_le_bytes([l, h])
}

impl Z80 {
    pub fn reset(&mut self) {
        let (interrupts, instructions) = (self.interrupts, self.instructions);
        *self = Z80 { interrupts, instructions, sp: 0xFFFF, ..Z80::default() };
        self.r[A] = 0xFF;
        self.r[F] = 0xFF;
    }

    pub fn bc(&self) -> u16 {
        word(self.r[C], self.r[B])
    }
    pub fn de(&self) -> u16 {
        word(self.r[E], self.r[D])
    }
    pub fn hl(&self) -> u16 {
        word(self.r[L], self.r[H])
    }
    pub fn af(&self) -> u16 {
        word(self.r[F], self.r[A])
    }
    /// BC, DE, HL or AF, by its high register.
    pub fn set_pair(&mut self, high: usize, v: u16) {
        let low = if high == A { F } else { high + 1 };
        self.r[high] = (v >> 8) as u8;
        self.r[low] = v as u8;
    }
    pub fn alt_pair(&self, high: usize) -> u16 {
        word(self.alt[if high == A { F } else { high + 1 }], self.alt[high])
    }

    fn hlx(&self, x: Ix) -> u16 {
        match x {
            Ix::Hl => self.hl(),
            Ix::Ix => self.ix,
            Ix::Iy => self.iy,
        }
    }
    fn set_hlx(&mut self, x: Ix, v: u16) {
        match x {
            Ix::Hl => self.set_pair(H, v),
            Ix::Ix => self.ix = v,
            Ix::Iy => self.iy = v,
        }
    }
    fn reg(&self, x: Ix, n: usize) -> u8 {
        match (x, n) {
            (Ix::Hl, _) | (_, 0..=3 | 7) => self.r[n],
            (_, H) => (self.hlx(x) >> 8) as u8,
            _ => self.hlx(x) as u8,
        }
    }
    fn set_reg(&mut self, x: Ix, n: usize, v: u8) {
        match (x, n) {
            (Ix::Hl, _) | (_, 0..=3 | 7) => self.r[n] = v,
            (_, H) => self.set_hlx(x, self.hlx(x) & 0xFF | (v as u16) << 8),
            _ => self.set_hlx(x, self.hlx(x) & 0xFF00 | v as u16),
        }
    }
    /// BC, DE, HL (or IX or IY) or SP.
    fn rp(&self, x: Ix, p: u8) -> u16 {
        match p {
            0 => self.bc(),
            1 => self.de(),
            2 => self.hlx(x),
            _ => self.sp,
        }
    }
    fn set_rp(&mut self, x: Ix, p: u8, v: u16) {
        match p {
            0 => self.set_pair(B, v),
            1 => self.set_pair(D, v),
            2 => self.set_hlx(x, v),
            _ => self.sp = v,
        }
    }
    fn flags(&mut self, f: u8) {
        self.r[F] = f;
        self.q = f;
    }
    fn condition(&self, y: u8) -> bool {
        let f = self.r[F];
        let set = f & [ZF, CF, PF, SF][(y >> 1) as usize & 3] != 0;
        set == (y & 1 != 0)
    }

    /// I and R, as the refresh cycle and idle ones put them on the bus.
    #[inline(always)]
    fn ir(&self) -> u16 {
        word(self.refresh, self.i)
    }
    fn opcode(&mut self, b: &mut impl Bus) -> u8 {
        let v = b.fetch(self.pc);
        b.refresh(self.ir());
        self.pc = self.pc.wrapping_add(1);
        self.refresh = self.refresh & 0x80 | self.refresh.wrapping_add(1) & 0x7F;
        v
    }
    fn next(&mut self, b: &mut impl Bus) -> u8 {
        let v = b.read(self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }
    fn next16(&mut self, b: &mut impl Bus) -> u16 {
        let l = self.next(b);
        word(l, self.next(b))
    }
    fn read16(&mut self, b: &mut impl Bus, a: u16) -> u16 {
        let l = b.read(a);
        word(l, b.read(a.wrapping_add(1)))
    }
    fn write16(&mut self, b: &mut impl Bus, a: u16, v: u16) {
        b.write(a, v as u8);
        b.write(a.wrapping_add(1), (v >> 8) as u8);
    }
    fn push(&mut self, b: &mut impl Bus, v: u16) {
        self.sp = self.sp.wrapping_sub(1);
        b.write(self.sp, (v >> 8) as u8);
        self.sp = self.sp.wrapping_sub(1);
        b.write(self.sp, v as u8);
    }
    fn pop(&mut self, b: &mut impl Bus) -> u16 {
        let v = self.read16(b, self.sp);
        self.sp = self.sp.wrapping_add(2);
        v
    }
    /// Where (HL) is: (IX+d) has its displacement read, and added.
    fn place(&mut self, b: &mut impl Bus, x: Ix, idle: u32) -> u16 {
        if x == Ix::Hl {
            return self.hl();
        }
        let d = self.next(b) as i8;
        b.idle(self.pc.wrapping_sub(1), idle);
        self.wz = self.hlx(x).wrapping_add(d as u16);
        self.wz
    }

    /// One instruction, or an interrupt.
    pub fn step(&mut self, b: &mut impl Bus) {
        if b.take_nmi() {
            return self.nmi(b);
        }
        if self.iff1 && !self.ei && b.interrupting() {
            return self.interrupt(b);
        }
        self.ei = false;
        self.ld_a_ir = false;
        self.instructions += 1;
        let mut q = std::mem::take(&mut self.q);
        if self.halted {
            b.fetch(self.pc);
            b.refresh(self.ir());
            self.refresh = self.refresh & 0x80 | self.refresh.wrapping_add(1) & 0x7F;
            return;
        }
        let mut op = self.opcode(b);
        let mut x = Ix::Hl;
        for _ in 0..256 {
            x = match op {
                0xDD => Ix::Ix,
                0xFD => Ix::Iy,
                _ => break,
            };
            // (To the flags, a prefix is an instruction of its own.)
            q = 0;
            op = self.opcode(b);
        }
        match op {
            0xCB => self.cb(b, x),
            0xED => self.ed(b),
            _ => self.main(b, op, x, q),
        }
    }

    fn nmi(&mut self, b: &mut impl Bus) {
        self.interrupts += 1;
        (self.halted, self.iff1, self.ei, self.q) = (false, false, false, 0);
        self.ld_a_ir = false;
        b.fetch(self.pc);
        b.refresh(self.ir());
        self.refresh = self.refresh & 0x80 | self.refresh.wrapping_add(1) & 0x7F;
        b.idle(self.ir(), 1);
        self.push(b, self.pc);
        self.pc = 0x66;
        self.wz = self.pc;
    }

    fn interrupt(&mut self, b: &mut impl Bus) {
        self.interrupts += 1;
        self.halted = false;
        self.iff1 = false;
        self.iff2 = false;
        self.q = 0;
        if self.ld_a_ir {
            self.r[F] &= !PF;
            self.ld_a_ir = false;
        }
        self.refresh = self.refresh & 0x80 | self.refresh.wrapping_add(1) & 0x7F;
        let v = b.acknowledge();
        self.push(b, self.pc);
        self.pc = if self.im == 2 {
            let at = word(v, self.i);
            self.read16(b, at)
        } else {
            // (Mode 0 reads the bus as an instruction: with nothing driving it, that's RST &38 too.)
            0x38
        };
        self.wz = self.pc;
    }

    fn main(&mut self, b: &mut impl Bus, op: u8, x: Ix, q: u8) {
        let (y, z) = (op >> 3 & 7, op & 7);
        let p = y >> 1;
        match op >> 6 {
            0 => match z {
                0 => match y {
                    0 => {}
                    1 => {
                        let v = self.af();
                        let w = self.alt_pair(A);
                        self.set_pair(A, w);
                        (self.alt[A], self.alt[F]) = ((v >> 8) as u8, v as u8);
                    }
                    2 => {
                        b.idle(self.ir(), 1);
                        let d = self.next(b);
                        self.r[B] = self.r[B].wrapping_sub(1);
                        if self.r[B] != 0 {
                            self.jump_relative(b, d);
                        }
                    }
                    _ => {
                        let d = self.next(b);
                        if y == 3 || self.condition(y - 4) {
                            self.jump_relative(b, d);
                        }
                    }
                },
                1 if y & 1 == 0 => {
                    let v = self.next16(b);
                    self.set_rp(x, p, v);
                }
                1 => {
                    b.idle(self.ir(), 7);
                    let (h, v) = (self.hlx(x), self.rp(x, p));
                    let r = h as u32 + v as u32;
                    self.wz = h.wrapping_add(1);
                    let f = self.r[F] & (SF | ZF | PF) | (r >> 8) as u8 & XY | ((h ^ v ^ r as u16) >> 8) as u8 & HF | (r >> 16) as u8;
                    self.flags(f);
                    self.set_hlx(x, r as u16);
                }
                2 => match y {
                    0 | 2 => {
                        let a = self.rp(x, p);
                        b.write(a, self.r[A]);
                        self.wz = word((a as u8).wrapping_add(1), self.r[A]);
                    }
                    1 | 3 => {
                        let a = self.rp(x, p);
                        self.r[A] = b.read(a);
                        self.wz = a.wrapping_add(1);
                    }
                    4 => {
                        let a = self.next16(b);
                        self.write16(b, a, self.hlx(x));
                        self.wz = a.wrapping_add(1);
                    }
                    5 => {
                        let a = self.next16(b);
                        let v = self.read16(b, a);
                        self.set_hlx(x, v);
                        self.wz = a.wrapping_add(1);
                    }
                    6 => {
                        let a = self.next16(b);
                        b.write(a, self.r[A]);
                        self.wz = word((a as u8).wrapping_add(1), self.r[A]);
                    }
                    _ => {
                        let a = self.next16(b);
                        self.r[A] = b.read(a);
                        self.wz = a.wrapping_add(1);
                    }
                },
                3 => {
                    b.idle(self.ir(), 2);
                    let v = self.rp(x, p);
                    self.set_rp(x, p, if y & 1 == 0 { v.wrapping_add(1) } else { v.wrapping_sub(1) });
                }
                4 | 5 => {
                    if y == 6 {
                        let a = self.place(b, x, 5);
                        let v = b.read(a);
                        b.idle(a, 1);
                        let v = self.inc_dec(v, z == 5);
                        b.write(a, v);
                    } else {
                        let v = self.reg(x, y as usize);
                        let v = self.inc_dec(v, z == 5);
                        self.set_reg(x, y as usize, v);
                    }
                }
                6 if y == 6 => {
                    if x == Ix::Hl {
                        let v = self.next(b);
                        b.write(self.hl(), v);
                    } else {
                        let d = self.next(b) as i8;
                        let v = self.next(b);
                        b.idle(self.pc.wrapping_sub(1), 2);
                        self.wz = self.hlx(x).wrapping_add(d as u16);
                        b.write(self.wz, v);
                    }
                }
                6 => {
                    let v = self.next(b);
                    self.set_reg(x, y as usize, v);
                }
                _ => self.accumulator(y, q),
            },
            1 if op == 0x76 => self.halted = true,
            1 if y == 6 => {
                let a = self.place(b, x, 5);
                b.write(a, self.r[z as usize]);
            }
            1 if z == 6 => {
                let a = self.place(b, x, 5);
                self.r[y as usize] = b.read(a);
            }
            1 => {
                let v = self.reg(x, z as usize);
                self.set_reg(x, y as usize, v);
            }
            2 => {
                let v = if z == 6 {
                    let a = self.place(b, x, 5);
                    b.read(a)
                } else {
                    self.reg(x, z as usize)
                };
                self.alu(y, v);
            }
            _ => match z {
                0 => {
                    b.idle(self.ir(), 1);
                    if self.condition(y) {
                        self.pc = self.pop(b);
                        self.wz = self.pc;
                    }
                }
                1 if y & 1 == 0 => {
                    let v = self.pop(b);
                    if p == 3 { self.set_pair(A, v) } else { self.set_rp(x, p, v) }
                }
                1 => match p {
                    0 => {
                        self.pc = self.pop(b);
                        self.wz = self.pc;
                    }
                    1 => {
                        for i in 0..6 {
                            std::mem::swap(&mut self.r[i], &mut self.alt[i]);
                        }
                    }
                    2 => self.pc = self.hlx(x),
                    _ => {
                        b.idle(self.ir(), 2);
                        self.sp = self.hlx(x);
                    }
                },
                2 => {
                    let a = self.next16(b);
                    self.wz = a;
                    if self.condition(y) {
                        self.pc = a;
                    }
                }
                3 => match y {
                    0 => {
                        self.pc = self.next16(b);
                        self.wz = self.pc;
                    }
                    2 => {
                        let n = self.next(b);
                        b.output(word(n, self.r[A]), self.r[A]);
                        self.wz = word(n.wrapping_add(1), self.r[A]);
                    }
                    3 => {
                        let port = word(self.next(b), self.r[A]);
                        self.r[A] = b.input(port);
                        self.wz = port.wrapping_add(1);
                    }
                    4 => {
                        let v = self.read16(b, self.sp);
                        b.idle(self.sp.wrapping_add(1), 1);
                        let h = self.hlx(x);
                        b.write(self.sp.wrapping_add(1), (h >> 8) as u8);
                        b.write(self.sp, h as u8);
                        b.idle(self.sp, 2);
                        self.set_hlx(x, v);
                        self.wz = v;
                    }
                    5 => {
                        let (d, h) = (self.de(), self.hl());
                        self.set_pair(D, h);
                        self.set_pair(H, d);
                    }
                    6 => (self.iff1, self.iff2) = (false, false),
                    _ => (self.iff1, self.iff2, self.ei) = (true, true, true),
                },
                4 => {
                    let a = self.next16(b);
                    self.wz = a;
                    if self.condition(y) {
                        b.idle(self.pc.wrapping_sub(1), 1);
                        self.push(b, self.pc);
                        self.pc = a;
                    }
                }
                5 if y & 1 == 0 => {
                    b.idle(self.ir(), 1);
                    let v = if p == 3 { self.af() } else { self.rp(x, p) };
                    self.push(b, v);
                }
                5 => {
                    let a = self.next16(b);
                    self.wz = a;
                    b.idle(self.pc.wrapping_sub(1), 1);
                    self.push(b, self.pc);
                    self.pc = a;
                }
                6 => {
                    let v = self.next(b);
                    self.alu(y, v);
                }
                _ => {
                    b.idle(self.ir(), 1);
                    self.push(b, self.pc);
                    self.pc = (y * 8) as u16;
                    self.wz = self.pc;
                }
            },
        }
    }

    fn jump_relative(&mut self, b: &mut impl Bus, d: u8) {
        b.idle(self.pc.wrapping_sub(1), 5);
        self.pc = self.pc.wrapping_add(d as i8 as u16);
        self.wz = self.pc;
    }

    fn inc_dec(&mut self, v: u8, dec: bool) -> u8 {
        let r = if dec { v.wrapping_sub(1) } else { v.wrapping_add(1) };
        let over = if dec { v == 0x80 } else { v == 0x7F };
        self.flags(self.r[F] & CF | sz(r) | (v ^ r) & HF | if over { PF } else { 0 } | if dec { NF } else { 0 });
        r
    }

    /// RLCA and its neighbours.
    fn accumulator(&mut self, y: u8, q: u8) {
        let (a, f) = (self.r[A], self.r[F]);
        let keep = f & (SF | ZF | PF);
        match y {
            0..=3 => {
                let (r, c) = match y {
                    0 => (a.rotate_left(1), a >> 7),
                    1 => (a.rotate_right(1), a & 1),
                    2 => (a << 1 | f & CF, a >> 7),
                    _ => (a >> 1 | f << 7, a & 1),
                };
                self.r[A] = r;
                self.flags(keep | r & XY | c);
            }
            4 => {
                let mut fix = 0;
                let mut c = f & CF;
                if f & HF != 0 || a & 15 > 9 {
                    fix = 6;
                }
                if c != 0 || a > 0x99 {
                    fix |= 0x60;
                    c = CF;
                }
                let r = if f & NF != 0 { a.wrapping_sub(fix) } else { a.wrapping_add(fix) };
                self.r[A] = r;
                self.flags(szp(r) | (a ^ r) & HF | f & NF | c);
            }
            5 => {
                self.r[A] = !a;
                self.flags(f & (SF | ZF | PF | CF) | HF | NF | !a & XY);
            }
            6 => self.flags(keep | ((q ^ f) | a) & XY | CF),
            _ => self.flags(keep | ((q ^ f) | a) & XY | if f & CF != 0 { HF } else { CF }),
        }
    }

    fn alu(&mut self, y: u8, v: u8) {
        let a = self.r[A];
        let carry = self.r[F] & CF;
        match y {
            0 | 1 => {
                let r = a as u16 + v as u16 + if y == 1 { carry as u16 } else { 0 };
                let t = r as u8;
                self.r[A] = t;
                self.flags(sz(t) | (a ^ v ^ t) & HF | ((a ^ t) & (v ^ t)) >> 5 & PF | (r >> 8) as u8);
            }
            2 | 3 | 7 => {
                let r = (a as u16).wrapping_sub(v as u16).wrapping_sub(if y == 3 { carry as u16 } else { 0 });
                let t = r as u8;
                let f = sz(t) | (a ^ v ^ t) & HF | ((a ^ v) & (a ^ t)) >> 5 & PF | NF | (r >> 8) as u8 & CF;
                if y == 7 {
                    self.flags(f & !XY | v & XY);
                } else {
                    self.r[A] = t;
                    self.flags(f);
                }
            }
            _ => {
                let r = match y {
                    4 => a & v,
                    5 => a ^ v,
                    _ => a | v,
                };
                self.r[A] = r;
                self.flags(szp(r) | if y == 4 { HF } else { 0 });
            }
        }
    }

    fn rotate(&mut self, y: u8, v: u8) -> u8 {
        let c = self.r[F] & CF;
        let (r, c) = match y {
            0 => (v.rotate_left(1), v >> 7),
            1 => (v.rotate_right(1), v & 1),
            2 => (v << 1 | c, v >> 7),
            3 => (v >> 1 | c << 7, v & 1),
            4 => (v << 1, v >> 7),
            5 => (v >> 1 | v & 0x80, v & 1),
            6 => (v << 1 | 1, v >> 7),
            _ => (v >> 1, v & 1),
        };
        self.flags(szp(r) | c);
        r
    }

    fn cb(&mut self, b: &mut impl Bus, x: Ix) {
        let (op, a) = if x == Ix::Hl {
            (self.opcode(b), self.hl())
        } else {
            let d = self.next(b) as i8;
            let op = self.next(b);
            b.idle(self.pc.wrapping_sub(1), 2);
            self.wz = self.hlx(x).wrapping_add(d as u16);
            (op, self.wz)
        };
        let (y, z) = (op >> 3 & 7, (op & 7) as usize);
        let memory = x != Ix::Hl || z == 6;
        let v = if memory {
            let v = b.read(a);
            b.idle(a, 1);
            v
        } else {
            self.r[z]
        };
        let r = match op >> 6 {
            0 => self.rotate(y, v),
            1 => {
                let t = v & 1 << y;
                let from = if memory { (self.wz >> 8) as u8 } else { v };
                self.flags(self.r[F] & CF | HF | t & SF | if t == 0 { ZF | PF } else { 0 } | from & XY);
                return;
            }
            2 => v & !(1 << y),
            _ => v | 1 << y,
        };
        if memory {
            b.write(a, r);
        }
        if z != 6 {
            // (IX+d) goes in the register as well.
            self.r[z] = r;
        }
    }

    fn ed(&mut self, b: &mut impl Bus) {
        let op = self.opcode(b);
        let (y, z) = (op >> 3 & 7, op & 7);
        let p = y >> 1;
        match op >> 6 {
            1 => match z {
                0 => {
                    let port = self.bc();
                    let v = b.input(port);
                    self.wz = port.wrapping_add(1);
                    self.flags(self.r[F] & CF | szp(v));
                    if y != 6 {
                        self.r[y as usize] = v;
                    }
                }
                1 => {
                    let port = self.bc();
                    b.output(port, if y == 6 { 0 } else { self.r[y as usize] });
                    self.wz = port.wrapping_add(1);
                }
                2 => {
                    b.idle(self.ir(), 7);
                    let (h, v, c) = (self.hl(), self.rp(Ix::Hl, p), (self.r[F] & CF) as u32);
                    self.wz = h.wrapping_add(1);
                    let sub = y & 1 == 0;
                    let r = if sub { (h as u32).wrapping_sub(v as u32).wrapping_sub(c) } else { h as u32 + v as u32 + c };
                    let t = r as u16;
                    let over = if sub { (h ^ v) & (h ^ t) } else { (h ^ t) & (v ^ t) };
                    let f = (t >> 8) as u8 & (SF | XY) | if t == 0 { ZF } else { 0 } | ((h ^ v ^ t) >> 8) as u8 & HF | (over >> 13) as u8 & PF
                        | if sub { NF } else { 0 } | (r >> 16) as u8 & CF;
                    self.flags(f);
                    self.set_pair(H, t);
                }
                3 => {
                    let a = self.next16(b);
                    if y & 1 == 0 {
                        self.write16(b, a, self.rp(Ix::Hl, p));
                    } else {
                        let v = self.read16(b, a);
                        self.set_rp(Ix::Hl, p, v);
                    }
                    self.wz = a.wrapping_add(1);
                }
                4 => {
                    let v = std::mem::take(&mut self.r[A]);
                    self.alu(2, v);
                }
                5 => {
                    self.pc = self.pop(b);
                    self.wz = self.pc;
                    self.iff1 = self.iff2;
                    b.returned();
                }
                6 => self.im = [0, 0, 1, 2][(y & 3) as usize],
                _ => match y {
                    0 | 1 => {
                        b.idle(self.ir(), 1);
                        if y == 0 { self.i = self.r[A] } else { self.refresh = self.r[A] }
                    }
                    2 | 3 => {
                        b.idle(self.ir(), 1);
                        let v = if y == 2 { self.i } else { self.refresh };
                        self.r[A] = v;
                        self.flags(self.r[F] & CF | sz(v) | if self.iff2 { PF } else { 0 });
                        self.ld_a_ir = true;
                    }
                    4 | 5 => {
                        let at = self.hl();
                        let (v, a) = (b.read(at), self.r[A]);
                        b.idle(at, 4);
                        let (m, a) = if y == 4 { (v >> 4 | a << 4, a & 0xF0 | v & 15) } else { (v << 4 | a & 15, a & 0xF0 | v >> 4) };
                        b.write(at, m);
                        self.r[A] = a;
                        self.wz = at.wrapping_add(1);
                        self.flags(self.r[F] & CF | szp(a));
                    }
                    _ => {}
                },
            },
            2 if y >= 4 && z < 4 => self.block(b, y, z),
            _ => {}
        }
    }

    fn block(&mut self, b: &mut impl Bus, y: u8, z: u8) {
        let step = if y & 1 == 0 { 1u16 } else { 0xFFFF };
        let again = y >= 6;
        let hl = self.hl();
        match z {
            0 => {
                let v = b.read(hl);
                let de = self.de();
                b.write(de, v);
                b.idle(de, 2);
                self.set_pair(H, hl.wrapping_add(step));
                self.set_pair(D, de.wrapping_add(step));
                let n = self.bc().wrapping_sub(1);
                self.set_pair(B, n);
                let t = v.wrapping_add(self.r[A]);
                self.flags(self.r[F] & (SF | ZF | CF) | t & XF | t << 4 & YF | if n != 0 { PF } else { 0 });
                if again && n != 0 {
                    self.repeat(b, de);
                    self.wz = self.pc.wrapping_add(1);
                }
            }
            1 => {
                let v = b.read(hl);
                b.idle(hl, 5);
                self.set_pair(H, hl.wrapping_add(step));
                self.wz = self.wz.wrapping_add(step);
                let n = self.bc().wrapping_sub(1);
                self.set_pair(B, n);
                let a = self.r[A];
                let r = a.wrapping_sub(v);
                let h = (a ^ v ^ r) & HF;
                let t = r.wrapping_sub(h >> 4);
                self.flags(self.r[F] & CF | r & SF | if r == 0 { ZF } else { 0 } | h | t & XF | t << 4 & YF | if n != 0 { PF } else { 0 } | NF);
                if again && n != 0 && r != 0 {
                    self.repeat(b, hl);
                    self.wz = self.pc.wrapping_add(1);
                }
            }
            _ => {
                b.idle(self.ir(), 1);
                let (v, k);
                if z == 2 {
                    let port = self.bc();
                    v = b.input(port);
                    self.wz = port.wrapping_add(step);
                    self.r[B] = self.r[B].wrapping_sub(1);
                    b.write(hl, v);
                    self.set_pair(H, hl.wrapping_add(step));
                    k = v as u16 + self.r[C].wrapping_add(step as u8) as u16;
                } else {
                    v = b.read(hl);
                    self.r[B] = self.r[B].wrapping_sub(1);
                    let port = self.bc();
                    b.output(port, v);
                    self.wz = port.wrapping_add(step);
                    self.set_pair(H, hl.wrapping_add(step));
                    k = v as u16 + self.r[L] as u16;
                }
                let n = self.r[B];
                let f = sz(n) | if v & 0x80 != 0 { NF } else { 0 } | if k > 255 { HF | CF } else { 0 } | parity(k as u8 & 7 ^ n);
                self.flags(f);
                if again && n != 0 {
                    self.repeat(b, if z == 2 { hl } else { self.bc() });
                    let mut f = self.r[F];
                    if f & CF != 0 {
                        f &= !HF;
                        if v & 0x80 != 0 {
                            f ^= parity(n.wrapping_sub(1) & 7) ^ PF;
                            f |= if n & 15 == 0 { HF } else { 0 };
                        } else {
                            f ^= parity(n.wrapping_add(1) & 7) ^ PF;
                            f |= if n & 15 == 15 { HF } else { 0 };
                        }
                    } else {
                        f ^= parity(n & 7) ^ PF;
                    }
                    self.flags(f);
                    self.wz = self.pc.wrapping_add(1);
                }
            }
        }
    }

    /// Goes round again: the address shows in two flags.
    fn repeat(&mut self, b: &mut impl Bus, at: u16) {
        b.idle(at, 5);
        self.pc = self.pc.wrapping_sub(2);
        self.flags(self.r[F] & !XY | (self.pc >> 8) as u8 & XY);
    }
}
