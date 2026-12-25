//! The ULA's picture: drawn eight pixels at a time, up to where the beam is,
//! whenever something it depends on is about to change.

use crate::computer::{rgb, Model, Picture};
use crate::state::{State, Sync};

pub const WIDTH: usize = 352;
pub const HEIGHT: usize = 288;
const CELLS: usize = WIDTH / 8;
/// Cells of border to the left, and lines above.
const LEFT: usize = 6;
const ABOVE: usize = 48;

/// When things happen, in T states.
#[derive(Clone, Copy)]
pub struct Timing {
    pub hz: u64,
    pub frame: u32,
    pub line: u32,
    /// The first pixel of the screen.
    pub pixel: u32,
    /// How long the interrupt's asked for.
    pub interrupt: u32,
    /// The first T state memory's held up, and for how long from there, round and round.
    contended: u32,
    pattern: [u8; 8],
    /// The +2A and +3 only hold up memory, not ports or the CPU's thinking.
    pub gate_array: bool,
}
impl Timing {
    pub fn of(m: Model) -> Timing {
        match m {
            Model::Spectrum16 | Model::Spectrum48 | Model::SpectrumPlus => Timing { hz: 3_500_000, frame: 69_888, line: 224, pixel: 14_336, interrupt: 32, contended: 14_335, pattern: [6, 5, 4, 3, 2, 1, 0, 0], gate_array: false },
            Model::Plus2A | Model::Plus3 => Timing { hz: 3_546_900, frame: 70_908, line: 228, pixel: 14_365, interrupt: 32, contended: 14_361, pattern: [1, 0, 7, 6, 5, 4, 3, 2], gate_array: true },
            _ => Timing { hz: 3_546_900, frame: 70_908, line: 228, pixel: 14_362, interrupt: 36, contended: 14_361, pattern: [6, 5, 4, 3, 2, 1, 0, 0], gate_array: false },
        }
    }
    /// The delay for each T state of a frame, and a little of the next.
    pub fn delays(&self) -> Vec<u8> {
        let mut d = vec![0; self.frame as usize + 1024];
        for y in 0..192 {
            for x in 0..128 {
                d[(self.contended + y * self.line + x) as usize] = self.pattern[x as usize & 7];
            }
        }
        d
    }
}

pub const COLOURS: [u32; 16] = [
    rgb(0, 0, 0), rgb(0, 0, 205), rgb(205, 0, 0), rgb(205, 0, 205), rgb(0, 205, 0), rgb(0, 205, 205), rgb(205, 205, 0), rgb(205, 205, 205),
    rgb(0, 0, 0), rgb(0, 0, 255), rgb(255, 0, 0), rgb(255, 0, 255), rgb(0, 255, 0), rgb(0, 255, 255), rgb(255, 255, 0), rgb(255, 255, 255),
];

pub struct Video {
    pub picture: Picture,
    pub time: Timing,
    pub border: u8,
    /// Frames, for FLASH.
    pub frames: u32,
    /// Cells drawn of this frame.
    drawn: usize,
    /// ULAplus: 64 colours, whether they're on, and which register's selected.
    pub palette: [u8; 64],
    pub plus: bool,
    pub register: u8,
    /// Paper and ink for every attribute, and the borders, as they are now.
    pairs: Vec<[u32; 2]>,
    borders: [u32; 8],
}
impl Sync for Video {
    fn sync(&mut self, s: &mut State) {
        self.border.sync(s);
        self.frames.sync(s);
        self.drawn.sync(s);
        self.palette.sync(s);
        self.plus.sync(s);
        self.register.sync(s);
        self.picture.number.sync(s);
        self.picture.ready.sync(s);
        if s.loading() {
            self.drawn = self.drawn.min(CELLS * HEIGHT);
            self.recolour();
        }
    }
}
impl Video {
    pub fn new(m: Model) -> Video {
        let time = Timing::of(m);
        // (A television has 7.375 million square pixels a second.)
        let mut v = Video { picture: Picture::new(WIDTH, HEIGHT, 7_375_000.0 / (time.hz * 2) as f32), time, border: 7, frames: 0, drawn: 0, palette: [0; 64], plus: false, register: 0, pairs: vec![[0; 2]; 256], borders: [0; 8] };
        v.recolour();
        v
    }
    pub fn recolour(&mut self) {
        let swap = self.frames & 16 != 0;
        let plus = |v: u8| {
            let three = |x: u8| x << 5 | x << 2 | x >> 1;
            let b = (v & 3) << 1 | (v & 3 != 0) as u8;
            rgb(three(v >> 2 & 7), three(v >> 5), three(b))
        };
        for a in 0..256usize {
            let (ink, paper) = (a & 7, a >> 3 & 7);
            self.pairs[a] = if self.plus {
                let set = a >> 6 << 4;
                [plus(self.palette[set + 8 + paper]), plus(self.palette[set + ink])]
            } else {
                let bright = a >> 3 & 8;
                let (i, p) = (COLOURS[ink + bright], COLOURS[paper + bright]);
                if a & 0x80 != 0 && swap { [i, p] } else { [p, i] }
            };
        }
        for (i, b) in self.borders.iter_mut().enumerate() {
            *b = if self.plus { plus(self.palette[8 + i]) } else { COLOURS[i] };
        }
    }

    /// The T state of the first cell of the picture.
    fn top(&self) -> u32 {
        self.time.pixel - ABOVE as u32 * self.time.line - LEFT as u32 * 4
    }

    /// Draws what the beam's passed by a time, with the screen's 6912 bytes as they are.
    #[inline]
    pub fn draw(&mut self, t: u32, screen: &[u8]) {
        let top = self.top();
        if t < top || self.drawn >= CELLS * HEIGHT {
            return;
        }
        while self.drawn < CELLS * HEIGHT {
            let (l, c) = (self.drawn / CELLS, self.drawn % CELLS);
            let start = top + l as u32 * self.time.line;
            let y = l.wrapping_sub(ABOVE);
            let x = c.wrapping_sub(LEFT);
            // The ULA reads the screen two cells at a time.
            let when = if y < 192 && x < 32 { start + (LEFT + (x & !1)) as u32 * 4 + 2 + (x as u32 & 1) * 2 } else { start + c as u32 * 4 };
            if when > t {
                return;
            }
            let out = &mut self.picture.pixels[l * WIDTH + c * 8..][..8];
            if y < 192 && x < 32 {
                let bits = screen[(y & 0xC0) << 5 | (y & 7) << 8 | (y & 0x38) << 2 | x];
                let pair = &self.pairs[screen[0x1800 + (y >> 3) * 32 + x] as usize];
                for (i, p) in out.iter_mut().enumerate() {
                    *p = pair[(bits >> (7 - i) & 1) as usize];
                }
            } else {
                out.fill(self.borders[self.border as usize & 7]);
            }
            self.drawn += 1;
        }
    }
    pub fn end_frame(&mut self) {
        self.picture.number += 1;
        self.picture.ready = true;
        self.drawn = 0;
        self.frames = self.frames.wrapping_add(1);
        if self.frames & 15 == 0 {
            self.recolour();
        }
    }

    /// What the ULA's reading at a time, which is what's seen at a port nothing answers.
    pub fn floating(&self, t: u32, screen: &[u8]) -> u8 {
        let Some(d) = t.checked_sub(self.time.pixel) else { return 0xFF };
        let (y, x) = ((d / self.time.line) as usize, d % self.time.line);
        if y >= 192 || x >= 128 {
            return 0xFF;
        }
        let c = (x / 8 * 2) as usize;
        let bits = |c: usize| screen[(y & 0xC0) << 5 | (y & 7) << 8 | (y & 0x38) << 2 | c];
        let colours = |c: usize| screen[0x1800 + (y >> 3) * 32 + c];
        match x & 7 {
            2 => bits(c),
            3 => colours(c),
            4 => bits(c + 1),
            5 => colours(c + 1),
            _ => 0xFF,
        }
    }
}
