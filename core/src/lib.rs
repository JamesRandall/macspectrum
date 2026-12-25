//! Sinclair's computers, from the ZX80 to the QL: the emulation core of MacSpectrum.
//!
//! It has no clocks, threads or UI. A `Session` has a `Computer`; whoever hosts it
//! says how long to run for and takes the picture and sound.

pub mod asm;
pub mod computer;
pub mod debug;
pub mod disasm;
pub mod disc;
pub mod expr;
pub mod fdc;
pub mod keys;
pub mod m68k;
pub mod media;
pub mod network;
pub mod png;
pub mod psg;
pub mod ql;
pub mod rewind;
pub mod session;
pub mod spectrum;
pub mod state;
pub mod symbols;
pub mod tape;
pub mod z80;
mod z80view;
pub mod zip;
pub mod zx81;
pub mod zxbasic;

pub use computer::{Computer, Model, Stop};
