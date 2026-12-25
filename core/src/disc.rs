//! Disc images: DSK and extended DSK, a sector at a time.

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Sector {
    /// What its ID says: track, head, sector and size.
    pub id: [u8; 4],
    pub st1: u8,
    pub st2: u8,
    /// Several copies, one after another, if it reads differently each time.
    pub data: Vec<u8>,
    pub copies: usize,
}

impl Sector {
    /// How long its ID says it is.
    pub fn size(&self) -> usize {
        128 << (self.id[3] & 7)
    }
    pub fn copy(&self, n: usize) -> &[u8] {
        let one = self.data.len() / self.copies.max(1);
        let k = n % self.copies.max(1);
        &self.data[k * one..(k + 1) * one]
    }
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Track {
    pub gap: u8,
    pub filler: u8,
    pub sectors: Vec<Sector>,
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Disc {
    pub sides: usize,
    /// Side 0's track 0, side 1's, side 0's track 1…
    pub tracks: Vec<Track>,
    pub protected: bool,
    /// How many times it's been written to.
    pub writes: u64,
}

fn word(d: &[u8], at: usize) -> usize {
    d[at] as usize | (d[at + 1] as usize) << 8
}

impl Disc {
    pub fn is(d: &[u8]) -> bool {
        d.len() > 256 && (d.starts_with(b"MV - CPC") || d.starts_with(b"EXTENDED"))
    }

    pub fn open(d: &[u8]) -> Result<Disc, String> {
        if !Disc::is(d) {
            return Err("That isn’t a +3 disc image: they’re DSK files.".into());
        }
        let extended = d[0] == b'E';
        let (tracks, sides) = (d[0x30] as usize, (d[0x31] as usize).clamp(1, 2));
        let mut disc = Disc { sides, ..Disc::default() };
        let mut at = 256;
        for n in 0..tracks * sides {
            let size = if extended { d.get(0x34 + n).map_or(0, |s| *s as usize * 256) } else { word(d, 0x32) };
            let mut t = Track { gap: 0x4E, filler: 0xE5, sectors: vec![] };
            // (Some images leave the end off.)
            if size > 0 && d.len() >= at + 256 && d[at..].starts_with(b"Track-Info") {
                let h = &d[at..at + 256];
                (t.gap, t.filler) = (h[0x16], h[0x17]);
                let mut from = at + 256;
                for s in 0..(h[0x15] as usize).min(29) {
                    let i = &h[0x18 + s * 8..][..8];
                    let mut sector = Sector { id: [i[0], i[1], i[2], i[3]], st1: i[4], st2: i[5], ..Sector::default() };
                    let full = sector.size();
                    let length = if extended { word(i, 6) } else { 128 << (h[0x14] & 7) };
                    let end = (from + length).min(d.len());
                    sector.data = d[from.min(end)..end].to_vec();
                    sector.data.resize(length, t.filler);
                    sector.copies = if extended && length > full && length % full == 0 { length / full } else { 1 };
                    from += length;
                    t.sectors.push(sector);
                }
            }
            disc.tracks.push(t);
            at += size;
        }
        Ok(disc)
    }

    pub fn save(&self) -> Vec<u8> {
        let mut out = vec![0; 256];
        out[..34].copy_from_slice(b"EXTENDED CPC DSK File\r\nDisk-Info\r\n");
        out[0x22..0x2D].copy_from_slice(b"MacSpectrum");
        out[0x30] = (self.tracks.len() / self.sides) as u8;
        out[0x31] = self.sides as u8;
        for (n, t) in self.tracks.iter().enumerate() {
            if t.sectors.is_empty() {
                continue;
            }
            let from = out.len();
            out.resize(from + 256, 0);
            let h = &mut out[from..];
            h[..12].copy_from_slice(b"Track-Info\r\n");
            h[0x10] = (n / self.sides) as u8;
            h[0x11] = (n % self.sides) as u8;
            h[0x14] = t.sectors[0].id[3];
            h[0x15] = t.sectors.len() as u8;
            (h[0x16], h[0x17]) = (t.gap, t.filler);
            for (i, s) in t.sectors.iter().enumerate() {
                let e = &mut h[0x18 + i * 8..][..8];
                e[..4].copy_from_slice(&s.id);
                (e[4], e[5]) = (s.st1, s.st2);
                e[6..8].copy_from_slice(&(s.data.len() as u16).to_le_bytes());
            }
            for s in &t.sectors {
                out.extend(&s.data);
            }
            out.resize(out.len().next_multiple_of(256), 0);
            out[0x34 + n] = ((out.len() - from) / 256) as u8;
        }
        out
    }

    pub fn track(&self, cylinder: usize, side: usize) -> Option<&Track> {
        if side >= self.sides { None } else { self.tracks.get(cylinder * self.sides + side) }
    }
    pub fn track_mut(&mut self, cylinder: usize, side: usize) -> Option<&mut Track> {
        if side >= self.sides {
            return None;
        }
        // Formatting can go a little past the end.
        while self.tracks.len() <= cylinder * self.sides + side && cylinder < 84 {
            self.tracks.push(Track::default());
        }
        self.tracks.get_mut(cylinder * self.sides + side)
    }
}
