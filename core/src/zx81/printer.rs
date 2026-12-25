//! The ZX Printer: two styli on a belt, sweeping across aluminised paper at their own
//! pace while the ROM watches port $FB and keeps up.

use crate::computer::{Printed, Printer};
use crate::sync_fields;

/// T states for a dot at full speed; slow is half that.
const DOT: u64 = 408;
/// Dots from one stylus reaching the paper to the next doing it, and how many are before the edge.
const ROW: u64 = 384;
const EDGE: u64 = 64;

#[derive(Default)]
pub struct ZxPrinter {
    pub on: bool,
    slow: bool,
    /// The stylus is burning.
    pub burning: bool,
    /// When the motor started, and the dots it's gone since.
    since: u64,
    dots: u64,
    row: [u8; 32],
    /// Latched until the port's written: the encoder's reached another dot, and the stylus the paper.
    dot: bool,
    edge: bool,
}
sync_fields!(ZxPrinter { on, slow, burning, since, dots, row, dot, edge });

impl ZxPrinter {
    fn pace(&self) -> u64 {
        if self.slow { DOT * 2 } else { DOT }
    }
    /// Moves the stylus to where it is by now.
    pub fn run(&mut self, now: u64, out: &mut Printer) {
        if !self.on {
            return;
        }
        let to = (now - self.since) / self.pace();
        // (Left running with nobody looking, it only feeds paper.)
        if to > self.dots + ROW * 64 {
            self.dots = to - to % ROW;
        }
        while self.dots < to {
            let at = self.dots % ROW;
            self.dots += 1;
            self.dot = true;
            if at + 1 == EDGE {
                self.edge = true;
            }
            if (EDGE..EDGE + 256).contains(&at) {
                let x = (at - EDGE) as usize;
                if self.burning {
                    self.row[x / 8] |= 0x80 >> (x % 8);
                }
                if x == 255 {
                    out.put(Printed::Dots(std::mem::take(&mut self.row)));
                }
            }
        }
    }
    pub fn read(&mut self, now: u64, out: &mut Printer) -> u8 {
        self.run(now, out);
        // (Bit 6 low says there's a printer.)
        0x3E | self.dot as u8 | (self.edge as u8) << 7
    }
    pub fn write(&mut self, now: u64, v: u8, out: &mut Printer) {
        self.run(now, out);
        let (on, slow) = (v & 4 == 0, v & 2 != 0);
        if !on && self.row != [0; 32] {
            out.put(Printed::Dots(std::mem::take(&mut self.row)));
        }
        if on != self.on || slow != self.slow {
            // It carries on from the dot it's at.
            self.dots = if on && self.on { self.dots % ROW } else { 0 };
            self.slow = slow;
            self.since = now.saturating_sub(self.dots * self.pace());
        }
        (self.on, self.burning) = (on, on && v & 0x80 != 0);
        (self.dot, self.edge) = (false, false);
    }
}
