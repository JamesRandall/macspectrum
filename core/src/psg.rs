//! The AY-3-8912: three tones, noise and an envelope, and a port or two.

use crate::state::{State, Sync};
use crate::sync_fields;

/// Measured, and not quite logarithmic.
const LEVELS: [f32; 16] = [0.0, 0.0137, 0.0205, 0.0291, 0.0423, 0.0618, 0.0847, 0.1369, 0.1691, 0.2647, 0.3527, 0.4499, 0.5704, 0.6873, 0.8482, 1.0];
/// Bits each register has.
const MASKS: [u8; 16] = [255, 15, 255, 15, 255, 15, 31, 255, 31, 31, 31, 255, 255, 15, 255, 255];
#[derive(Clone, Default)]
pub struct Tone {
    count: u16,
    high: bool,
}
sync_fields!(Tone { count, high });

pub struct Psg {
    pub regs: [u8; 16],
    pub selected: u8,
    tones: [Tone; 3],
    noise_count: u8,
    noise: u32,
    env_count: u32,
    env_step: u8,
    env_done: bool,
    /// Channels not to be heard (for the debugger; not part of the machine).
    pub muted: u8,
    /// Channels A and C to the sides, as the headphone socket had them.
    pub stereo: bool,
    /// What each channel's putting out, for meters.
    pub levels: [f32; 3],
}

impl Default for Psg {
    fn default() -> Self {
        Psg {
            regs: [0; 16], selected: 0, tones: Default::default(), noise_count: 0, noise: 1, env_count: 0, env_step: 0, env_done: false,
            muted: 0, stereo: true, levels: [0.0; 3],
        }
    }
}

impl Sync for Psg {
    fn sync(&mut self, s: &mut State) {
        self.regs.sync(s);
        self.selected.sync(s);
        self.tones.sync(s);
        self.noise_count.sync(s);
        self.noise.sync(s);
        self.env_count.sync(s);
        self.env_step.sync(s);
        self.env_done.sync(s);
    }
}

impl Psg {
    pub fn reset(&mut self) {
        let old = std::mem::take(self);
        (self.muted, self.stereo) = (old.muted, old.stereo);
    }

    pub fn write(&mut self, v: u8) {
        let r = (self.selected & 15) as usize;
        self.regs[r] = v & MASKS[r];
        if r == 13 {
            (self.env_count, self.env_step, self.env_done) = (0, 0, false);
        }
    }

    pub fn read(&self, port: u8) -> u8 {
        match self.selected & 15 {
            14 if self.regs[7] & 0x40 == 0 => port,
            14 => self.regs[14] & port,
            r => self.regs[r as usize],
        }
    }

    pub fn period(&self, channel: usize) -> u16 {
        u16::from_le_bytes([self.regs[channel * 2], self.regs[channel * 2 + 1]])
    }

    /// The envelope's level now, 0 to 15.
    pub fn envelope(&self) -> u8 {
        let shape = self.regs[13];
        let (cont, attack, alternate, hold) = (shape & 8 != 0, shape & 4 != 0, shape & 2 != 0, shape & 1 != 0);
        let ramp = self.env_step & 15;
        let second = self.env_step & 16 != 0;
        if self.env_done {
            return if cont && (attack != alternate) && hold { 15 } else { 0 };
        }
        let up = attack != (second && cont && alternate);
        if up { ramp } else { 15 - ramp }
    }

    /// 8 of its clocks' worth: what's heard, left and right.
    pub fn tick(&mut self) -> (f32, f32) {
        for i in 0..3 {
            let p = self.period(i).max(1);
            let t = &mut self.tones[i];
            t.count += 1;
            if t.count >= p {
                t.count = 0;
                t.high = !t.high;
            }
        }
        self.noise_count += 1;
        if self.noise_count >= self.regs[6].max(1) * 2 {
            self.noise_count = 0;
            self.noise = self.noise >> 1 | ((self.noise ^ self.noise >> 3) & 1) << 16;
        }
        self.env_count += 1;
        let p = u16::from_le_bytes([self.regs[11], self.regs[12]]).max(1) as u32 * 2;
        if self.env_count >= p {
            self.env_count = 0;
            if !self.env_done {
                self.env_step += 1;
                let shape = self.regs[13];
                if self.env_step == 16 && (shape & 8 == 0 || shape & 1 != 0) {
                    self.env_done = true;
                }
                self.env_step &= 31;
            }
        }
        let e = self.envelope();
        let mut out = [0f32; 3];
        for i in 0..3 {
            let mix = self.regs[7] >> i;
            let on = (self.tones[i].high || mix & 1 != 0) && (self.noise & 1 != 0 || mix & 8 != 0);
            let v = self.regs[8 + i];
            let level = LEVELS[if v & 16 != 0 { e } else { v & 15 } as usize];
            if on && self.muted >> i & 1 == 0 {
                out[i] = level;
            }
            self.levels[i] = self.levels[i].max(out[i]);
        }
        if self.stereo { (out[0] + out[1] * 0.6 + out[2] * 0.25, out[2] + out[1] * 0.6 + out[0] * 0.25) } else { let m = (out[0] + out[1] + out[2]) * 0.62; (m, m) }
    }
}
