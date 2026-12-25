//! Snapshots: SNA, Z80 (all three versions) and SZX.

use crate::computer::Model;
use crate::z80::{self, Z80};
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use std::io::{Read, Write};

/// What they all come down to.
#[derive(Default)]
pub struct Snapshot {
    pub cpu: Z80,
    pub border: u8,
    pub port_7ffd: u8,
    pub port_1ffd: u8,
    pub ay: Option<([u8; 16], u8)>,
    /// RAM banks, 16K each.
    pub banks: Vec<(u8, Vec<u8>)>,
    /// T states since the frame began.
    pub t: u32,
    pub is_128: bool,
}

fn word(d: &[u8], at: usize) -> u16 {
    d.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}
/// A register pair, low byte first as files have them.
fn pair(set: &mut [u8; 8], high: usize, low: usize, v: u16) {
    (set[high], set[low]) = ((v >> 8) as u8, v as u8);
}

pub fn open(ext: &str, d: &[u8]) -> Result<Snapshot, String> {
    if d.starts_with(b"ZXST") {
        return szx(d);
    }
    match ext {
        "sna" => sna(d),
        _ => z80(d),
    }
}

fn sna(d: &[u8]) -> Result<Snapshot, String> {
    let is_128 = d.len() >= 131_103;
    if d.len() != 49_179 && !is_128 {
        return Err("That isn’t a Spectrum’s SNA: they’re 49179, 131103 or 147487 bytes.".into());
    }
    let mut s = Snapshot { is_128, border: d[26] & 7, ..Snapshot::default() };
    let c = &mut s.cpu;
    c.i = d[0];
    pair(&mut c.alt, z80::H, z80::L, word(d, 1));
    pair(&mut c.alt, z80::D, z80::E, word(d, 3));
    pair(&mut c.alt, z80::B, z80::C, word(d, 5));
    pair(&mut c.alt, z80::A, z80::F, word(d, 7));
    pair(&mut c.r, z80::H, z80::L, word(d, 9));
    pair(&mut c.r, z80::D, z80::E, word(d, 11));
    pair(&mut c.r, z80::B, z80::C, word(d, 13));
    (c.iy, c.ix) = (word(d, 15), word(d, 17));
    (c.iff1, c.iff2) = (d[19] & 4 != 0, d[19] & 4 != 0);
    c.refresh = d[20];
    pair(&mut c.r, z80::A, z80::F, word(d, 21));
    (c.sp, c.im) = (word(d, 23), d[25].min(2));
    let bank = |i: usize| d[27 + i * 0x4000..][..0x4000].to_vec();
    if is_128 {
        c.pc = word(d, 49_179);
        s.port_7ffd = d[49_181];
        let top = s.port_7ffd & 7;
        s.banks = vec![(5, bank(0)), (2, bank(1)), (top, bank(2))];
        for (i, b) in (0..8).filter(|b| ![5, 2, top].contains(b)).enumerate() {
            if let Some(x) = d.get(49_183 + i * 0x4000..49_183 + (i + 1) * 0x4000) {
                s.banks.push((b, x.to_vec()));
            }
        }
    } else {
        s.banks = vec![(5, bank(0)), (2, bank(1)), (0, bank(2))];
        // The program counter's on its stack.
        let at = c.sp;
        if at < 0x4000 {
            return Err("That SNA’s stack is in the ROM, so there’s no telling where it was.".into());
        }
        let peek = |a: u16| d[27 + (a as usize).max(0x4000) - 0x4000];
        c.pc = u16::from_le_bytes([peek(at), peek(at.wrapping_add(1))]);
        c.sp = at.wrapping_add(2);
    }
    Ok(s)
}

/// Runs of the same byte are ED ED, how many, and it.
fn unpack(d: &[u8], length: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(length);
    let mut i = 0;
    while i < d.len() && out.len() < length {
        if d[i] == 0xED && d.get(i + 1) == Some(&0xED) && i + 3 < d.len() {
            out.extend(std::iter::repeat_n(d[i + 3], d[i + 2] as usize));
            i += 4;
        } else {
            out.push(d[i]);
            i += 1;
        }
    }
    out.resize(length, 0);
    out
}
fn pack(d: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    let mut i = 0;
    while i < d.len() {
        let n = d[i..].iter().take(255).take_while(|b| **b == d[i]).count();
        if n >= 5 || (d[i] == 0xED && n >= 2) {
            out.extend([0xED, 0xED, n as u8, d[i]]);
            i += n;
        } else {
            out.push(d[i]);
            i += 1;
            // (What follows a lone ED can't start a run.)
            if d[i - 1] == 0xED && i < d.len() {
                out.push(d[i]);
                i += 1;
            }
        }
    }
    out
}

fn z80(d: &[u8]) -> Result<Snapshot, String> {
    if d.len() < 32 {
        return Err("That isn’t a Z80 snapshot.".into());
    }
    let mut s = Snapshot::default();
    let c = &mut s.cpu;
    (c.r[z80::A], c.r[z80::F]) = (d[0], d[1]);
    pair(&mut c.r, z80::B, z80::C, word(d, 2));
    pair(&mut c.r, z80::H, z80::L, word(d, 4));
    (c.pc, c.sp, c.i) = (word(d, 6), word(d, 8), d[10]);
    let f = if d[12] == 255 { 1 } else { d[12] };
    c.refresh = d[11] & 0x7F | f << 7;
    s.border = f >> 1 & 7;
    pair(&mut c.r, z80::D, z80::E, word(d, 13));
    pair(&mut c.alt, z80::B, z80::C, word(d, 15));
    pair(&mut c.alt, z80::D, z80::E, word(d, 17));
    pair(&mut c.alt, z80::H, z80::L, word(d, 19));
    (c.alt[z80::A], c.alt[z80::F]) = (d[21], d[22]);
    (c.iy, c.ix) = (word(d, 23), word(d, 25));
    (c.iff1, c.iff2, c.im) = (d[27] != 0, d[28] != 0, (d[29] & 3).min(2));
    if c.pc != 0 {
        let m = if f & 0x20 != 0 { unpack(&d[30..], 0xC000) } else { let mut m = d[30..].to_vec(); m.resize(0xC000, 0); m };
        s.banks = [5, 2, 0].iter().zip(m.chunks(0x4000)).map(|(b, m)| (*b, m.to_vec())).collect();
        return Ok(s);
    }
    let extra = word(d, 30) as usize;
    if d.len() < 32 + extra || extra < 23 {
        return Err("That Z80 snapshot’s damaged.".into());
    }
    c.pc = word(d, 32);
    let v3 = extra >= 54;
    s.is_128 = matches!((d[34], v3), (3, false) | (4..=6, true) | (7..=13, _));
    s.port_7ffd = d[35];
    let mut ay = [0; 16];
    ay.copy_from_slice(&d[39..55]);
    if s.is_128 || d[37] & 4 != 0 {
        s.ay = Some((ay, d[38]));
    }
    if extra >= 55 {
        s.port_1ffd = d[86];
    }
    if v3 {
        // It counts down a quarter of a frame at a time.
        let quarter = if s.is_128 { 17_727 } else { 17_472 };
        let low = (word(d, 55) as u32).min(quarter - 1);
        s.t = ((d[57] as u32 + 1) & 3) * quarter + (quarter - 1 - low);
    }
    let mut at = 32 + extra;
    while at + 3 <= d.len() {
        let (n, page) = (word(d, at) as usize, d[at + 2]);
        at += 3;
        let (size, packed) = if n == 0xFFFF { (0x4000, false) } else { (n, true) };
        let b = &d[at..(at + size).min(d.len())];
        at += size;
        let bank = match (s.is_128, page) {
            (true, 3..=10) => page - 3,
            (false, 4) => 2,
            (false, 5) => 0,
            (false, 8) => 5,
            _ => continue,
        };
        let mut m = if packed { unpack(b, 0x4000) } else { b.to_vec() };
        m.resize(0x4000, 0);
        s.banks.push((bank, m));
    }
    Ok(s)
}

fn szx(d: &[u8]) -> Result<Snapshot, String> {
    let mut s = Snapshot { is_128: d.get(6).is_some_and(|m| *m >= 2), ..Snapshot::default() };
    let mut at = 8;
    let mut found = false;
    while at + 8 <= d.len() {
        let id = &d[at..at + 4];
        let n = u32::from_le_bytes(d[at + 4..at + 8].try_into().unwrap()) as usize;
        at += 8;
        let b = d.get(at..at.saturating_add(n)).ok_or("That SZX snapshot’s damaged.")?;
        at += n;
        match id {
            b"Z80R" if n >= 37 => {
                let c = &mut s.cpu;
                for (i, (h, l)) in [(z80::A, z80::F), (z80::B, z80::C), (z80::D, z80::E), (z80::H, z80::L)].into_iter().enumerate() {
                    pair(&mut c.r, h, l, word(b, i * 2));
                    pair(&mut c.alt, h, l, word(b, 8 + i * 2));
                }
                (c.ix, c.iy, c.sp, c.pc) = (word(b, 16), word(b, 18), word(b, 20), word(b, 22));
                (c.i, c.refresh, c.iff1, c.iff2, c.im) = (b[24], b[25], b[26] != 0, b[27] != 0, b[28].min(2));
                s.t = u32::from_le_bytes(b[29..33].try_into().unwrap());
                (c.ei, c.halted) = (b[34] & 1 != 0, b[34] & 2 != 0);
                c.wz = word(b, 35);
                found = true;
            }
            b"SPCR" if n >= 4 => (s.border, s.port_7ffd, s.port_1ffd) = (b[0] & 7, b[1], b[2]),
            b"AY\0\0" if n >= 18 => s.ay = Some((b[2..18].try_into().unwrap(), b[1])),
            b"RAMP" if n > 3 => {
                let mut m = vec![];
                if word(b, 0) & 1 != 0 {
                    ZlibDecoder::new(&b[3..]).take(0x4000).read_to_end(&mut m).map_err(|_| "That SZX snapshot’s damaged.")?;
                } else {
                    m = b[3..].to_vec();
                }
                m.resize(0x4000, 0);
                if b[2] < 8 {
                    s.banks.push((b[2], m));
                }
            }
            _ => {}
        }
    }
    if !found { Err("That SZX snapshot has no registers.".into()) } else { Ok(s) }
}

pub fn save(ext: &str, s: &Snapshot, m: Model) -> Result<Vec<u8>, String> {
    let c = &s.cpu;
    let alt = |h: usize, l: usize| u16::from_le_bytes([c.alt[l], c.alt[h]]).to_le_bytes();
    let bank = |n: u8| s.banks.iter().find(|b| b.0 == n).map_or(vec![0; 0x4000], |b| b.1.clone());
    match ext {
        "sna" => {
            let mut o = vec![c.i];
            for v in [alt(z80::H, z80::L), alt(z80::D, z80::E), alt(z80::B, z80::C), alt(z80::A, z80::F), c.hl().to_le_bytes(), c.de().to_le_bytes(), c.bc().to_le_bytes(), c.iy.to_le_bytes(), c.ix.to_le_bytes()] {
                o.extend(v);
            }
            o.extend([(c.iff2 as u8) << 2, c.refresh]);
            o.extend(c.af().to_le_bytes());
            let sp = if s.is_128 { c.sp } else { c.sp.wrapping_sub(2) };
            if !s.is_128 && sp < 0x4000 {
                return Err("An SNA keeps where it was on the stack, and that’s in the ROM just now. Save a Z80 or SZX instead.".into());
            }
            o.extend(sp.to_le_bytes());
            o.extend([c.im, s.border]);
            let top = if s.is_128 { s.port_7ffd & 7 } else { 0 };
            for b in [5, 2, top] {
                o.extend(bank(b));
            }
            if s.is_128 {
                o.extend(c.pc.to_le_bytes());
                o.extend([s.port_7ffd, 0]);
                for b in (0..8).filter(|b| ![5, 2, top].contains(b)) {
                    o.extend(bank(b));
                }
            } else {
                for (i, b) in c.pc.to_le_bytes().iter().enumerate() {
                    let a = sp.wrapping_add(i as u16);
                    if a >= 0x4000 {
                        o[27 + a as usize - 0x4000] = *b;
                    }
                }
            }
            Ok(o)
        }
        "z80" => {
            let mut o = vec![c.r[z80::A], c.r[z80::F]];
            o.extend(c.bc().to_le_bytes());
            o.extend(c.hl().to_le_bytes());
            o.extend([0, 0]);
            o.extend(c.sp.to_le_bytes());
            o.extend([c.i, c.refresh & 0x7F, c.refresh >> 7 | s.border << 1]);
            for v in [c.de().to_le_bytes(), alt(z80::B, z80::C), alt(z80::D, z80::E), alt(z80::H, z80::L)] {
                o.extend(v);
            }
            o.extend([c.alt[z80::A], c.alt[z80::F]]);
            o.extend(c.iy.to_le_bytes());
            o.extend(c.ix.to_le_bytes());
            o.extend([c.iff1 as u8, c.iff2 as u8, c.im]);
            let mut e = vec![0u8; 55];
            e[..2].copy_from_slice(&c.pc.to_le_bytes());
            e[2] = match m {
                Model::Plus3 => 7,
                Model::Plus2A => 13,
                Model::Plus2 => 12,
                Model::Spectrum128 => 4,
                _ => 0,
            };
            e[3] = s.port_7ffd;
            if let Some((r, n)) = &s.ay {
                e[5] = 4;
                e[6] = *n;
                e[7..23].copy_from_slice(r);
            }
            let quarter = if s.is_128 { 17_727 } else { 17_472 };
            let t = s.t.min(quarter * 4 - 1);
            e[23..25].copy_from_slice(&((quarter - 1 - t % quarter) as u16).to_le_bytes());
            e[25] = ((t / quarter + 3) & 3) as u8;
            e[54] = s.port_1ffd;
            o.extend((e.len() as u16).to_le_bytes());
            o.extend(e);
            for (b, d) in &s.banks {
                let page = if s.is_128 { b + 3 } else { match b { 5 => 8, 2 => 4, _ => 5 } };
                let p = pack(d);
                if p.len() < 0x4000 {
                    o.extend((p.len() as u16).to_le_bytes());
                    o.push(page);
                    o.extend(p);
                } else {
                    o.extend([0xFF, 0xFF, page]);
                    o.extend(d);
                }
            }
            Ok(o)
        }
        "szx" => {
            let id = match m {
                Model::Spectrum16 => 0,
                Model::Spectrum48 | Model::SpectrumPlus => 1,
                Model::Spectrum128 => 2,
                Model::Plus2 => 3,
                Model::Plus2A => 4,
                _ => 5,
            };
            let mut o = b"ZXST\x01\x04".to_vec();
            o.extend([id, 0]);
            let mut chunk = |n: &[u8; 4], d: &[u8]| {
                o.extend(n);
                o.extend((d.len() as u32).to_le_bytes());
                o.extend(d);
            };
            let mut maker = [0u8; 36];
            maker[..11].copy_from_slice(b"MacSpectrum");
            chunk(b"CRTR", &maker);
            let mut r = vec![];
            for set in [&c.r, &c.alt] {
                for (h, l) in [(z80::A, z80::F), (z80::B, z80::C), (z80::D, z80::E), (z80::H, z80::L)] {
                    r.extend([set[l], set[h]]);
                }
            }
            for v in [c.ix, c.iy, c.sp, c.pc] {
                r.extend(v.to_le_bytes());
            }
            r.extend([c.i, c.refresh, c.iff1 as u8, c.iff2 as u8, c.im]);
            r.extend(s.t.to_le_bytes());
            r.extend([0, c.ei as u8 | (c.halted as u8) << 1]);
            r.extend(c.wz.to_le_bytes());
            chunk(b"Z80R", &r);
            chunk(b"SPCR", &[s.border, s.port_7ffd, s.port_1ffd, s.border, 0, 0, 0, 0]);
            if let Some((r, n)) = &s.ay {
                let mut a = vec![if s.is_128 { 0 } else { 2 }, *n];
                a.extend(r);
                chunk(b"AY\0\0", &a);
            }
            for (b, d) in &s.banks {
                let mut z = ZlibEncoder::new(vec![1, 0, *b], Compression::default());
                let _ = z.write_all(d);
                chunk(b"RAMP", &z.finish().map_err(|e| e.to_string())?);
            }
            Ok(o)
        }
        e => Err(format!("MacSpectrum can’t save a Spectrum as “.{e}”: use sna, z80 or szx.")),
    }
}
