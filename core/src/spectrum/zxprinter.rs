//! The ZX Printer: two wires on a belt, burning away a silver paper's coat.

use crate::sync_fields;

#[derive(Default)]
pub struct ZxPrinter {
    running: bool,
    slow: bool,
    burning: bool,
    /// Dots since a wire came to the paper: 256 are on it.
    x: u16,
    next: u64,
    /// These stay until something's written.
    at_dot: bool,
    at_paper: bool,
    row: [u8; 32],
    pub used: u64,
    pub rows: Vec<u8>,
}
sync_fields!(ZxPrinter { running, slow, burning, x, next, at_dot, at_paper, row, used, rows });

/// From one wire to the next.
const BELT: u16 = 384;

impl ZxPrinter {
    fn each(&self) -> u64 {
        if self.slow { 880 } else { 440 }
    }
    fn run(&mut self, now: u64) {
        while self.running && now >= self.next {
            self.next += self.each();
            if self.x < 256 {
                if self.burning {
                    self.row[self.x as usize >> 3] |= 0x80 >> (self.x & 7);
                }
                if self.x == 255 {
                    self.row_done();
                }
            }
            self.x = (self.x + 1) % BELT;
            self.at_paper |= self.x == 0;
            self.at_dot |= self.x < 256;
        }
    }
    fn row_done(&mut self) {
        self.rows.extend(self.row);
        self.row = [0; 32];
    }
    pub fn read(&mut self, now: u64) -> u8 {
        self.run(now);
        // Bit 6 is low as there's a printer.
        0x3E | self.at_dot as u8 | (self.at_paper as u8) << 7
    }
    pub fn write(&mut self, now: u64, v: u8) {
        self.run(now);
        self.used = now;
        let run = v & 4 == 0;
        if run && !self.running {
            // A wire's just short of the paper.
            (self.x, self.next) = (BELT - 16, now + self.each());
        }
        if !run && self.running && (200..256).contains(&self.x) {
            // (Stopped as the last dots were going down.)
            self.row_done();
        }
        self.running = run;
        (self.slow, self.burning) = (v & 2 != 0, v & 0x80 != 0);
        (self.at_dot, self.at_paper) = (false, false);
    }
    pub fn is_running(&self) -> bool {
        self.running
    }
}
