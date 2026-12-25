//! What files are, whichever machine they're for.

use crate::computer::Model::{self, *};
use crate::tape::{is_tap, Tape};
use crate::zip;
use std::path::Path;

/// Everything with a Spectrum's keyboard and screen, in the order to try.
const SPECTRUMS: [Model; 7] = [Spectrum48, SpectrumPlus, Spectrum128, Plus2, Plus2A, Plus3, Spectrum16];
const ON_128: [Model; 4] = [Spectrum128, Plus2, Plus2A, Plus3];

pub fn extension(n: &str) -> String {
    n.rsplit_once('.').map_or(String::new(), |e| e.1.to_lowercase())
}

/// The machines a file could be for, best first. None if it isn't known, or (like BASIC as text) could be for any.
pub fn suits(name: &str, d: &[u8]) -> Option<Vec<Model>> {
    let ext = extension(name);
    let e = ext.as_str();
    let word = |i: usize| d.get(i..i + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
    if d.starts_with(b"MV - CPC") || d.starts_with(b"EXTENDED") {
        return Some(vec![Plus3]);
    }
    if d.starts_with(b"ZXST") {
        return Some(match d.get(6) {
            Some(0) => vec![Spectrum16],
            Some(1) => vec![Spectrum48, SpectrumPlus],
            Some(2) => vec![Spectrum128, Plus2],
            Some(3) => vec![Plus2, Spectrum128],
            Some(4) => vec![Plus2A, Plus3],
            _ => vec![Plus3, Plus2A],
        });
    }
    if d.starts_with(b"QLPAK") || zip::is(d) {
        return Some(vec![Ql]);
    }
    if let Some(l) = crate::zx81::on_tape(d) {
        return Some(l.to_vec());
    }
    match e {
        "p" | "81" | "p81" => Some(vec![Zx81, Ts1000]),
        "o" | "80" => Some(vec![Zx80]),
        "mdv" | "mdi" | "win" | "qxl" => Some(vec![Ql]),
        "sna" => Some(if d.len() > 49_179 { ON_128.to_vec() } else { SPECTRUMS[..6].to_vec() }),
        "z80" if !is_source(d) => {
            let hardware = d.get(34).copied().unwrap_or(0);
            let v3 = word(30) >= 54;
            Some(match (word(6), hardware) {
                (0, 3) if !v3 => ON_128.to_vec(),
                (0, 4..=6) if v3 => ON_128.to_vec(),
                (0, 9) => ON_128.to_vec(),
                (0, 12) => vec![Plus2, Spectrum128],
                (0, 7 | 8) => vec![Plus3, Plus2A],
                (0, 13) => vec![Plus2A, Plus3],
                _ => SPECTRUMS[..6].to_vec(),
            })
        }
        "tap" | "tzx" | "mdr" | "scr" | "trd" | "scl" | "mgt" | "img" | "szx" => Some(SPECTRUMS.to_vec()),
        _ if d.starts_with(b"ZXTape!\x1A") => Some(SPECTRUMS.to_vec()),
        _ if is_tap(d) => Some(SPECTRUMS.to_vec()),
        _ => None,
    }
}

/// `.z80` is both a snapshot and what some call source.
pub fn is_source(d: &[u8]) -> bool {
    !d.is_empty() && d.iter().take(400).all(|b| matches!(b, 9 | 10 | 13 | 32..=126 | 128..))
}

/// Whether anything here can use it.
fn wanted(name: &str, d: &[u8]) -> bool {
    suits(name, d).is_some() || Tape::is(d) || matches!(extension(name).as_str(), "bas" | "asm" | "rom" | "wav" | "csw")
}

/// Reads a file; from a ZIP, the thing in it that's for one of these.
pub fn read(path: &str, member: Option<&str>) -> Result<(String, Vec<u8>), String> {
    let d = std::fs::read(path).map_err(|e| e.to_string())?;
    let name = Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // (A QLPAK is a ZIP, but the QL opens it.)
    if !zip::is(&d) || extension(&name) == "qlpak" || member.is_none() && crate::ql::is_zip(&d) {
        return Ok((name, d));
    }
    let files = zip::files(&d)?;
    let f = match member {
        Some(m) => files.into_iter().find(|f| f.0 == m),
        None => files.into_iter().find(|f| wanted(&f.0, &f.1)),
    };
    f.ok_or("There’s nothing for a Sinclair in that ZIP file.".into())
}
