//! The Spectrum as the session, the debugger and the app see it.

use super::*;
use crate::disasm::Instruction;
use crate::disc::Disc;
use crate::media::extension;
use crate::tape::{is_tap, Tape};
use if1::Cartridge;
use serde_json::{json, Value};

const JOYSTICKS: [(&str, &str); 6] = [("none", "None"), ("kempston", "Kempston"), ("sinclair1", "Sinclair 1 (6–0)"), ("sinclair2", "Sinclair 2 (1–5)"), ("cursor", "Cursor (Protek)"), ("fuller", "Fuller")];
const AYS: [(&str, &str); 3] = [("none", "None"), ("melodik", "Melodik (the 128’s sound)"), ("fuller", "Fuller Box")];
const DACS: [(&str, &str); 3] = [("none", "None"), ("specdrum", "SpecDrum"), ("covox", "Covox")];
const DISCS: [(&str, &str); 4] = [("none", "None"), ("plusd", "+D"), ("disciple", "DISCiPLE"), ("beta", "Beta 128 (needs a TR-DOS ROM)")];

/// Which of a list `v` names.
fn pick(l: &[(&str, &str)], v: &Value, what: &str) -> Result<u8, String> {
    let v = v.as_str().unwrap_or("none");
    l.iter().position(|x| x.0 == v).map(|n| n as u8).ok_or(format!("“{v}” isn’t a {what}: {}.", l.iter().map(|x| x.0).collect::<Vec<_>>().join(", ")))
}
fn choices(l: &[(&str, &str)]) -> Value {
    l.iter().map(|x| json!({"id": x.0, "name": x.1})).collect()
}
/// A ROM from a file, or None to take it out.
fn rom(v: &Value, sizes: &[usize]) -> Result<Option<Rom>, String> {
    let Some(p) = v.as_str().filter(|p| !p.is_empty()) else { return Ok(None) };
    let d = std::fs::read(p).map_err(|e| format!("The ROM can’t be read: {e}"))?;
    if !sizes.contains(&d.len()) {
        return Err(format!("That ROM’s {} bytes, and one for this is {}.", d.len(), sizes.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(" or ")));
    }
    Ok(Some(Arc::new(d)))
}

/// What a drive number means: discs first, then Microdrives.
enum Slot {
    Fdc(usize),
    Wd(usize),
    Micro(usize),
}

impl Spectrum {
    fn slot(&self, n: usize) -> Result<Slot, String> {
        let discs = if self.bus.model == Model::Plus3 || self.bus.fitted.disc > 0 { 2 } else { 0 };
        if n < discs {
            return Ok(if self.bus.model == Model::Plus3 { Slot::Fdc(n) } else { Slot::Wd(n) });
        }
        if self.bus.fitted.if1 && n < discs + 8 {
            return Ok(Slot::Micro(n - discs));
        }
        Err(if discs == 0 && !self.bus.fitted.if1 { "This machine has no drives: fit an Interface 1, a +D or a DISCiPLE.".into() } else { "There’s no such drive.".into() })
    }
    fn disc(&self, s: &Slot) -> Option<&Arc<Disc>> {
        match s {
            Slot::Fdc(n) => self.bus.fdc.drives[*n].disc.as_ref(),
            Slot::Wd(n) => self.bus.wd.drives[*n].disc.as_ref(),
            Slot::Micro(_) => None,
        }
    }
    fn disc_mut(&mut self, s: &Slot) -> &mut Option<Arc<Disc>> {
        match s {
            Slot::Fdc(n) => &mut self.bus.fdc.drives[*n].disc,
            Slot::Wd(n) | Slot::Micro(n) => &mut self.bus.wd.drives[*n].disc,
        }
    }
    fn drive_name(&self, s: &Slot) -> String {
        match s {
            Slot::Fdc(n) => format!("Drive {}:", ["A", "B"][*n]),
            Slot::Wd(n) if self.bus.fitted.disc == 3 => format!("Drive {}", ["A", "B"][*n]),
            Slot::Wd(n) => format!("Drive {}", n + 1),
            Slot::Micro(n) => format!("Microdrive {}", n + 1),
        }
    }
    /// Fits something a file needs.
    fn fit(&mut self, f: impl FnOnce(&mut Fitted)) {
        let was = self.bus.fitted.clone();
        f(&mut self.bus.fitted);
        if self.bus.fitted != was {
            self.rom_changed();
            self.power_cycle();
        }
    }
    fn boot(&mut self) {
        self.power_cycle();
        self.bus.input = [0; INPUT];
        self.wait(self.boot_seconds());
        self.bus.sound.output.clear();
    }

    fn load_snapshot(&mut self, x: snapshot::Snapshot) -> Result<(), String> {
        if x.is_128 && !self.bus.is_128() {
            return Err("That snapshot’s of a 128.".into());
        }
        self.power_cycle();
        let b = &mut self.bus;
        for (n, d) in &x.banks {
            b.mem[*n as usize * 0x4000..][..0x4000].copy_from_slice(d);
        }
        // A 48K's snapshot on a 128 has the 48K ROM, and no going back.
        (b.port_7ffd, b.port_1ffd) = if x.is_128 { (x.port_7ffd, x.port_1ffd) } else if b.is_128() { (0x30, if b.is_plus3() { 4 } else { 0 }) } else { (0, 0) };
        b.over = Over::None;
        b.remap();
        (b.video.border, b.ula) = (x.border, x.border);
        if let Some((r, n)) = x.ay {
            for (i, v) in r.iter().enumerate() {
                b.psg.selected = i as u8;
                b.psg.write(*v);
            }
            b.psg.selected = n;
            if !b.is_128() && b.fitted.ay == 0 {
                b.fitted.ay = 1;
            }
        }
        b.t = x.t.min(b.video.time.frame - 1);
        b.sound_at = b.now();
        self.cpu = x.cpu;
        self.compose();
        Ok(())
    }

    fn drive_do(&mut self, a: &Value, what: &str, n: usize) -> Answer {
        let s = self.slot(n)?;
        let name = || a["name"].as_str().ok_or("Which file? Give its “name”.".to_string());
        let path = || a["path"].as_str().ok_or("Where? Give a “path”.".to_string());
        if let Slot::Micro(n) = s {
            let slot = &mut self.bus.if1.drives[n].cartridge;
            match what {
                "eject" => *slot = None,
                "blank" => *slot = Some(Arc::new(Cartridge::blank(a["title"].as_str().unwrap_or("Blank")))),
                _ => {
                    let c = Arc::make_mut(slot.as_mut().ok_or("There’s no cartridge in that Microdrive.")?);
                    match what {
                        "protect" => c.protected = a["on"].as_bool().unwrap_or(true),
                        "save" => std::fs::write(path()?, c.save()).map_err(|e| e.to_string())?,
                        "delete" => _ = c.delete(name()?).then_some(()).ok_or("There’s no such file on the cartridge.")?,
                        "rename" => _ = c.rename(name()?, a["to"].as_str().ok_or("What to? Give “to”.")?).then_some(()).ok_or("There’s no such file on the cartridge.")?,
                        "extract" => {
                            let n = name()?;
                            let f = c.files().into_iter().find(|f| f.0.eq_ignore_ascii_case(n)).ok_or(format!("There’s no “{n}” on the cartridge."))?;
                            let k = micro_kind(&f.1);
                            let d = if k.is_some() { &f.1[9..] } else { &f.1[..] };
                            std::fs::write(path()?, as_wanted(path()?, n, d, k)).map_err(|e| e.to_string())?;
                        }
                        "add" => {
                            let p = path()?;
                            for (n, k, d) in parts_of(p, a)? {
                                let mut f = vec![k.kind];
                                f.extend((d.len() as u16).to_le_bytes());
                                // (A program's variables, then its line; code's address.)
                                f.extend(if k.kind == 0 { 0x5CCBu16 } else { k.first }.to_le_bytes());
                                f.extend(if k.kind == 0 { k.second } else { 0xFFFF }.to_le_bytes());
                                f.extend(if k.kind == 0 { k.first } else { 0xFFFF }.to_le_bytes());
                                f.extend(d);
                                c.add(&n, &f)?;
                            }
                        }
                        _ => return Err(format!("A Microdrive can’t “{what}”.")),
                    }
                }
            }
            return self.drive(&json!({"drive": a["drive"]}));
        }
        let plus3 = matches!(s, Slot::Fdc(_));
        let system = self.bus.fitted.disc;
        let slot = self.disc_mut(&s);
        match what {
            "eject" => *slot = None,
            "blank" => *slot = Some(Arc::new(if plus3 { files::blank_plus3() } else if system == 3 { files::blank_trd() } else { files::blank_mgt() })),
            _ => {
                let d = Arc::make_mut(slot.as_mut().ok_or("There’s no disc in that drive.")?);
                match what {
                    "protect" => d.protected = a["on"].as_bool().unwrap_or(true),
                    "save" => {
                        let i = self.drive_image(n).unwrap();
                        std::fs::write(path()?, i).map_err(|e| e.to_string())?;
                    }
                    "extract" => {
                        let (x, k) = if plus3 { files::cpm_extract(d, name()?)? } else if system == 3 { return Err("Files can’t be taken off a TR-DOS disc here.".into()) } else { files::mgt_extract(d, name()?)? };
                        std::fs::write(path()?, as_wanted(path()?, name()?, &x, k)).map_err(|e| e.to_string())?;
                    }
                    "delete" | "rename" | "add" if !plus3 => return Err("Only a +3’s discs, and Microdrive cartridges, can be changed from outside.".into()),
                    "delete" => files::cpm_delete(d, name()?)?,
                    "rename" => files::cpm_rename(d, name()?, a["to"].as_str().ok_or("What to? Give “to”.")?)?,
                    "add" => {
                        for (n, k, x) in parts_of(path()?, a)? {
                            let n: String = n.to_uppercase().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.').collect();
                            let (stem, ext) = n.split_once('.').unwrap_or((&n, ""));
                            let n = format!("{}.{}", &stem[..stem.len().min(8)], &ext[..ext.len().min(3)]);
                            files::cpm_write(d, n.trim_end_matches('.'), &files::with_header(k, &x))?;
                        }
                    }
                    _ => return Err(format!("A disc can’t “{what}”: eject, blank, protect, save, add, extract, delete or rename.")),
                }
            }
        }
        self.drive(&json!({"drive": a["drive"]}))
    }
}

/// The nine bytes before a file on a Microdrive.
pub(super) fn micro_kind(d: &[u8]) -> Option<files::Kind> {
    let w = |i: usize| u16::from_le_bytes([d[i], d[i + 1]]);
    (d.len() >= 9 && d[0] < 4 && w(1) as usize <= d.len() - 9).then(|| if d[0] == 0 { files::Kind { kind: 0, first: w(7), second: w(5) } } else { files::Kind { kind: d[0], first: w(3), second: 0 } })
}
/// A file on its way out: a program as text or either as a tape, if that's what the name says.
fn as_wanted(path: &str, name: &str, d: &[u8], k: Option<files::Kind>) -> Vec<u8> {
    match (extension(path).as_str(), k) {
        ("bas", Some(k)) if k.kind == 0 => {
            let p = &d[..(k.second as usize).min(d.len())];
            zxbasic::list(p, 0, true).iter().map(|l| format!("{} {}\n", l.number, l.text)).collect::<String>().into_bytes()
        }
        ("tap", Some(k)) => {
            let mut out = vec![];
            crate::tape::tap_block(&mut out, 0, &crate::tape::header(k.kind, name, d.len() as u16, k.first, if k.kind == 3 { 0x8000 } else { k.second }));
            crate::tape::tap_block(&mut out, 0xFF, d);
            out
        }
        _ => d.to_vec(),
    }
}
/// What a file on the Mac is, going the other way: each thing on a tape, BASIC as text, or code.
fn parts_of(path: &str, a: &Value) -> Result<Vec<(String, files::Kind, Vec<u8>)>, String> {
    let d = std::fs::read(path).map_err(|e| e.to_string())?;
    let file = std::path::Path::new(path).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let name = a["name"].as_str().map(String::from).unwrap_or(file);
    if extension(path) == "bas" {
        let (k, p) = Spectrum::program_of(&String::from_utf8_lossy(&d), true)?;
        return Ok(vec![(name, files::Kind { first: a["line"].as_u64().unwrap_or(0x8000) as u16, ..k }, p)]);
    }
    if is_tap(&d) || d.starts_with(b"ZXTape!\x1A") {
        let t = Tape::open(&d, 3_500_000)?;
        let b: Vec<&[u8]> = t.blocks.iter().map(|b| &b.data[..]).filter(|d| d.len() > 2).collect();
        let out: Vec<_> = b.windows(2).filter_map(|w| {
            let h = crate::tape::Header::of(w[0])?;
            Some((h.name.clone(), files::Kind { kind: h.kind, first: h.first, second: h.second }, w[1][1..w[1].len() - 1].to_vec()))
        }).collect();
        return if out.is_empty() { Err("There’s nothing with a header on that tape.".into()) } else { Ok(out) };
    }
    if d.len() > 65535 {
        return Err("That’s too big for a Spectrum.".into());
    }
    Ok(vec![(name, files::Kind { kind: 3, first: a["address"].as_u64().unwrap_or(32768) as u16, second: 0 }, d)])
}

impl Computer for Spectrum {
    fn model(&self) -> Model {
        self.bus.model
    }
    fn hz(&self) -> u64 {
        self.bus.video.time.hz
    }
    fn now(&self) -> u64 {
        self.bus.now()
    }
    fn frame_cycles(&self) -> u64 {
        self.bus.video.time.frame as u64
    }
    fn step(&mut self) {
        self.one();
    }
    fn run(&mut self, target: u64, frame: bool) -> Stop {
        while self.bus.now() < target {
            self.one();
            if self.bus.video.picture.ready {
                self.bus.video.picture.ready = false;
                if frame {
                    return Stop::Frame;
                }
            }
        }
        Stop::Done
    }
    fn power_cycle(&mut self) {
        let b = &mut self.bus;
        // Memory comes on in stripes, more or less.
        for (i, v) in b.mem[..KEPT].iter_mut().enumerate() {
            *v = if i & 0x80 != 0 { 0xFF } else { 0 };
        }
        b.mem[DISC_RAM..KEPT].fill(0);
        (b.video.palette, b.video.plus) = ([0; 64], false);
        let drives = std::mem::take(&mut b.if1.drives);
        b.if1 = If1::default();
        b.if1.drives = drives;
        self.reset();
    }
    fn reset(&mut self) {
        self.cpu.reset();
        let b = &mut self.bus;
        (b.port_7ffd, b.port_1ffd, b.swapped, b.nmi, b.pressed) = (0, 0, false, false, false);
        // The +D has the first word; a DISCiPLE and TR-DOS wait their turn.
        b.over = if b.fitted.disc == 1 { Over::Disc } else { Over::None };
        b.psg.reset();
        b.ay_out = (0.0, 0.0);
        b.fdc.reset();
        b.wd.reset();
        for d in &mut b.if1.drives {
            d.motor = false;
        }
        b.typist.stop();
        b.video.recolour();
        b.press();
        b.remap();
        let now = b.now();
        b.zx.write(now, 4);
        if b.started {
            (b.tape.playing, b.started) = (false, false);
        }
    }
    fn boot_seconds(&self) -> f64 {
        match self.bus.model {
            Model::Spectrum16 => 1.2,
            _ if self.bus.fitted.disc > 0 => 5.0,
            Model::Plus2A | Model::Plus3 => 4.5,
            _ if self.bus.is_128() => 2.8,
            _ => 2.0,
        }
    }
    fn is_loading(&self) -> bool {
        self.bus.typist.busy() || self.bus.tape.running() && (self.bus.tape.heard > 0 || self.bus.started)
    }

    fn picture(&self) -> &Picture {
        &self.bus.video.picture
    }
    fn picture_mut(&mut self) -> &mut Picture {
        &mut self.bus.video.picture
    }
    fn compose(&mut self) {
        self.bus.draw();
    }
    fn scanline(&self) -> u32 {
        self.bus.t / self.bus.video.time.line
    }
    fn scanlines(&self) -> u32 {
        self.bus.video.time.frame / self.bus.video.time.line
    }
    fn sound(&mut self) -> &mut Sound {
        let now = self.bus.now();
        self.bus.sound_to(now);
        &mut self.bus.sound
    }
    fn input(&self) -> Input {
        self.bus.input
    }
    fn set_input(&mut self, i: Input) {
        self.bus.input = i;
        self.bus.press();
    }
    fn type_text(&mut self, t: &str) {
        self.type_now(t);
    }
    fn is_typing(&self) -> bool {
        self.bus.typist.busy()
    }
    fn stop_typing(&mut self) {
        self.bus.typist.stop();
        self.bus.press();
    }
    fn screen_text(&self) -> Vec<String> {
        self.text_now()
    }
    fn printer(&mut self) -> &mut Printer {
        let now = self.bus.now();
        self.bus.print(now);
        &mut self.bus.printer
    }
    fn lights(&mut self) -> u32 {
        let b = &self.bus;
        let now = b.now();
        let near = |t: u64| t > 0 && now < t + 700_000;
        let mut l = b.tape.running() as u32 | (b.tape.recording as u32) << 1 | (b.typist.busy() as u32) << 5 | ((b.tape.running() && b.tape.heard > 0) as u32) << 7;
        if b.model == Model::Plus3 {
            l |= (b.fdc.motor as u32) << 6 | (b.fdc.writing as u32) << 4;
            if now < b.fdc.active_until {
                l |= 4 << b.fdc.last_unit();
            }
        }
        if b.fitted.disc > 0 && now < b.wd.active_until {
            l |= 1 << 6 | 4 << (b.wd.drive & 1) | (b.wd.writing as u32) << 4;
        }
        if let (true, Some(n)) = (b.fitted.if1, b.if1.running()) {
            l |= 1 << 6 | (near(b.if1.writing) as u32) << 4 | if n < 2 { 4 << n } else { 0 };
        }
        l | (near(b.if1.net_used) as u32) << 8
    }

    fn pc(&self) -> u32 {
        self.cpu.pc as u32
    }
    fn sp(&self) -> u32 {
        self.cpu.sp as u32
    }
    fn interrupts(&self) -> u64 {
        self.cpu.interrupts
    }
    fn register(&self, n: &str) -> Option<u32> {
        let b = &self.bus;
        self.cpu.named(n).or_else(|| Some(match n.to_lowercase().as_str() {
            "scanline" => self.scanline(),
            "t" | "tstate" => b.t,
            "frame" => b.video.picture.number as u32,
            "border" => b.video.border as u32,
            "bank" => b.port_7ffd as u32 & 7,
            "rom" => b.rom_page() as u32,
            "line" => self.line_now().unwrap_or(0),
            _ => return None,
        }))
    }
    fn set_register(&mut self, n: &str, v: u32) -> bool {
        self.cpu.set_named(n, v)
    }
    fn registers(&self) -> Value {
        self.cpu.describe()
    }
    fn trace_line(&self) -> String {
        self.cpu.trace_line()
    }
    fn instruction(&self, at: u32, name: &dyn Fn(u32) -> Option<String>) -> Instruction {
        crate::disasm::disassemble(at as u16, &|a| self.bus.peek(a), name)
    }
    fn call_stack(&self) -> Vec<CallFrame> {
        self.cpu.call_stack(&|a| self.bus.peek(a))
    }

    fn address_space(&self) -> u32 {
        0x10000
    }
    fn peek(&self, a: u32) -> u8 {
        match self.physical(a) {
            Some(p) => self.bus.mem[p],
            None if a < 0x10000 => self.bus.peek(a as u16),
            None => 0xFF,
        }
    }
    fn poke(&mut self, a: u32, v: u8) -> bool {
        match self.physical(a) {
            Some(p) if p < KEPT => {
                self.bus.draw();
                self.bus.mem[p] = v;
                true
            }
            None if a < 0x10000 => self.bus.poke(a as u16, v),
            _ => false,
        }
    }
    fn regions(&self) -> Vec<Region> {
        self.regions_now()
    }
    fn place(&self, a: u32) -> String {
        self.place_of(a)
    }
    fn is_rom(&self, a: u32) -> bool {
        a < 0x10000 && self.bus.into[a as usize >> 13] == NOWHERE && self.bus.map[a as usize >> 13] != NOTHING || a >= 0x10000 + ROM as u32
    }
    fn watch(&mut self) -> &mut Option<Box<Watch>> {
        &mut self.bus.watch
    }
    fn port_name(&self, p: u32) -> String {
        self.port_named(p as u16)
    }
    fn system_symbols(&self) -> Vec<(u32, String)> {
        inspect::symbols(self.bus.is_128())
    }

    fn hardware(&self) -> Value {
        self.hardware_now()
    }
    fn configuration(&self) -> Value {
        let (f, o) = (&self.bus.fitted, &self.bus.own);
        json!({
            "joystick": JOYSTICKS[f.joysticks[0] as usize].0, "joystick2": JOYSTICKS[f.joysticks[1] as usize].0, "mouse": f.mouse, "if1": f.if1, "zxprinter": f.zx_printer, "ay": AYS[f.ay as usize].0, "dac": DACS[f.dac as usize].0, "ulaplus": f.ula_plus,
            "disc": DISCS[f.disc as usize].0, "issue2": f.issue_2, "rom": o.main.is_some(), "cartridge": o.cartridge.is_some(), "multiface": o.multiface.is_some(), "beta": o.beta.is_some(),
        })
    }
    fn options(&self) -> Value {
        let c = self.configuration();
        let is_128 = self.bus.is_128();
        let plus3 = self.bus.is_plus3();
        let mut l = vec![];
        let mut add = |id: &str, name: &str, about: &str, kind: &str, list: Value| l.push(json!({"id": id, "name": name, "about": about, "kind": kind, "choices": list, "value": c[id]}));
        add("joystick", "Joystick", "What the first controller’s plugged into.", "choice", choices(&JOYSTICKS));
        add("joystick2", "Second joystick", "And the second.", "choice", choices(&JOYSTICKS));
        add("mouse", "Kempston Mouse", "The Mac’s mouse, for the programs that know of one.", "switch", json!([]));
        if !plus3 {
            add("if1", "Interface 1", "Eight Microdrives, a network and RS232.", "switch", json!([]));
            add("zxprinter", "ZX Printer", "LPRINT, LLIST and COPY, on silver paper.", "switch", json!([]));
            add("disc", "Disc interface", "3½-inch drives. The +D and DISCiPLE need a system disc.", "choice", choices(&DISCS));
            add("beta", "TR-DOS ROM", "16K, for the Beta 128. It’s not MacSpectrum’s to give away: use your own.", "rom", json!([]));
        }
        if !is_128 {
            add("ay", "Sound chip", "The 128’s AY-3-8912, on a 48K.", "choice", choices(&AYS));
        }
        add("dac", "Sampled sound", "Eight bits to a loudspeaker.", "choice", choices(&DACS));
        add("ulaplus", "ULAplus", "64 colours from 256, for the programs that know of it.", "switch", json!([]));
        add("cartridge", "Interface 2 cartridge", "A 16K ROM in place of BASIC. It starts at once.", "rom", json!([]));
        add("multiface", "Multiface", "Its 8K ROM, from your own. The red button’s in the Machine menu.", "rom", json!([]));
        if !is_128 {
            add("issue2", "Issue 2 keyboard", "The first Spectrums read the keyboard a little differently, and a few games mind.", "switch", json!([]));
        }
        add("rom", "Another ROM", "In place of the one it was made with.", "rom", json!([]));
        json!(l)
    }
    /// Besides `options`, {"button": true} presses the Multiface's or disc interface's.
    fn configure(&mut self, a: &Value) -> Result<bool, String> {
        let mut f = self.bus.fitted.clone();
        let mut o = self.bus.own.clone();
        let plus3 = self.bus.is_plus3();
        let size = match self.bus.model { Model::Plus2A | Model::Plus3 => 0x10000, _ if self.bus.is_128() => 0x8000, _ => 0x4000 };
        for (k, v) in a.as_object().into_iter().flatten() {
            let on = || v.as_bool().ok_or(format!("“{k}” should be true or false."));
            // (What it was before, told back: a ROM that's there or isn't.)
            if v.is_boolean() && matches!(k.as_str(), "rom" | "cartridge" | "multiface" | "beta") && v == &self.configuration()[k] {
                continue;
            }
            match k.as_str() {
                "joystick" => f.joysticks[0] = pick(&JOYSTICKS, v, "joystick")?,
                "joystick2" => f.joysticks[1] = pick(&JOYSTICKS, v, "joystick")?,
                "mouse" => f.mouse = on()?,
                "if1" => f.if1 = on()?,
                "zxprinter" => f.zx_printer = on()?,
                "ay" => f.ay = pick(&AYS, v, "sound chip")?,
                "dac" => f.dac = pick(&DACS, v, "sound interface")?,
                "ulaplus" => f.ula_plus = on()?,
                "disc" => f.disc = pick(&DISCS, v, "disc interface")?,
                "issue2" => f.issue_2 = on()?,
                "rom" => o.main = rom(v, &[size])?,
                "cartridge" => o.cartridge = rom(v, &[0x4000, 0x2000])?,
                "multiface" => o.multiface = rom(v, &[0x2000])?,
                "beta" => o.beta = rom(v, &[0x4000])?,
                "button" => {
                    if self.bus.own.multiface.is_none() && self.bus.fitted.disc == 0 {
                        return Err("There’s nothing fitted with a button.".into());
                    }
                    (self.bus.nmi, self.bus.pressed) = (true, true);
                }
                _ => return Err(format!("There’s no “{k}” for this machine.")),
            }
        }
        if plus3 && (f.if1 || f.disc > 0 || f.zx_printer) {
            return Err("The +2A and +3’s expansion port is different, and that doesn’t work with it.".into());
        }
        if f.disc == 3 && o.beta.is_none() {
            return Err("A Beta 128 needs its TR-DOS ROM: choose one first.".into());
        }
        if self.bus.is_128() {
            f.ay = 0;
        }
        let was = &self.bus.fitted;
        // Joysticks and the like can be plugged in while it's on. (It was never wise with the real thing.)
        let off = f.if1 != was.if1 || f.disc != was.disc || o != self.bus.own;
        if !f.ula_plus {
            self.bus.video.plus = false;
            self.bus.video.recolour();
        }
        (self.bus.fitted, self.bus.own) = (f, o);
        self.rom_changed();
        self.bus.press();
        if off {
            self.power_cycle();
        }
        Ok(off)
    }
    fn settings(&mut self, a: &Value) -> Value {
        let now = self.bus.now();
        self.bus.sound_to(now);
        let b = &mut self.bus;
        for (k, v) in a.as_object().into_iter().flatten() {
            match (k.as_str(), v.as_bool()) {
                ("tapeSound", Some(v)) => b.settings.tape_sound = v,
                ("fastLoad", Some(v)) => b.settings.fast_load = v,
                ("fastDisc", Some(v)) => (b.settings.fast_disc, b.fdc.fast, b.wd.fast) = (v, v, v),
                ("autoplay", Some(v)) => b.settings.autoplay = v,
                ("stereo", Some(v)) => b.psg.stereo = v,
                ("mutedChannels", _) => b.psg.muted = v.as_u64().unwrap_or(0) as u8,
                _ => {}
            }
        }
        json!({"tapeSound": b.settings.tape_sound, "fastLoad": b.settings.fast_load, "fastDisc": b.settings.fast_disc, "autoplay": b.settings.autoplay, "stereo": b.psg.stereo, "mutedChannels": b.psg.muted})
    }

    fn basic_line(&self) -> Option<u32> {
        self.line_now()
    }
    fn statement(&self) -> Option<Statement> {
        self.statement_now()
    }
    fn basic_error(&self) -> Option<String> {
        self.error_now()
    }
    fn basic_depth(&self) -> u32 {
        self.depth_now()
    }
    fn listing(&self) -> Vec<BasicLine> {
        self.list_now()
    }
    fn set_listing(&mut self, text: &str) -> Result<usize, String> {
        self.set_program(text)
    }
    fn variables(&self) -> Vec<Variable> {
        self.variables_now()
    }
    fn run_command(&self) -> &'static str {
        "RUN"
    }

    fn knows(&self, name: &str, d: &[u8]) -> Option<&'static str> {
        if Tape::is(d) || d.starts_with(b"ZXTape!\x1A") || extension(name) == "tap" || extension(name).is_empty() && is_tap(d) {
            return Some("tape");
        }
        if Disc::is(d) {
            return Some("disc");
        }
        Some(match extension(name).as_str() {
            "sna" | "z80" | "szx" => "snapshot",
            "mgt" | "img" | "trd" | "scl" => "disc",
            "mdr" => "microdrive",
            "rom" => "cartridge",
            "bas" | "txt" => "basic",
            "scr" if d.len() >= 6912 => "screen",
            "bin" | "code" => "code",
            _ => return None,
        })
    }
    fn insert(&mut self, name: &str, d: &[u8], drive: usize, start: bool, a: &Value) -> Answer {
        let ext = extension(name);
        let kind = self.knows(name, d).ok_or("MacSpectrum doesn’t know that sort of file.")?;
        match kind {
            "tape" => {
                let t = Arc::new(Tape::open(d, self.hz())?);
                let now = self.now();
                self.bus.sound_to(now);
                self.bus.tape.run(now);
                let first = t.files().into_iter().next().map(|f| f.header);
                self.bus.tape.insert(Some(t));
                (self.bus.tape.playing, self.bus.started) = (false, false);
                if start {
                    self.boot();
                    self.bus.tape.seek(0);
                    if self.is_menu() {
                        // The Tape Loader, or just the Loader.
                        self.bus.typist.press(&[0x60]);
                    } else {
                        match first {
                            Some(h) if h.kind == 3 => self.type_now(&format!("LOAD \"\"CODE\n\u{1}\u{1}RANDOMIZE USR {}\n", h.first)),
                            _ => self.type_now("LOAD \"\"\n"),
                        }
                    }
                }
            }
            "snapshot" => {
                let s = snapshot::open(&ext, d)?;
                self.load_snapshot(s)?;
            }
            "disc" if Disc::is(d) => {
                if self.bus.model != Model::Plus3 {
                    return Err("Only the +3 has drives for that.".into());
                }
                let x = Disc::open(d)?;
                self.bus.fdc.drives[drive & 1].disc = Some(Arc::new(x));
                if start {
                    self.boot();
                    self.bus.typist.press(&[0x60]);
                }
            }
            "disc" => {
                if self.bus.is_plus3() {
                    return Err("The +2A and +3 can’t have that disc interface.".into());
                }
                let beta = matches!(ext.as_str(), "trd" | "scl");
                let disc = match ext.as_str() {
                    "trd" => wd::plain(d, 16, 256, 1, 2, false),
                    "scl" => files::scl(d)?,
                    e => wd::plain(d, 10, 512, 1, 2, e == "img"),
                };
                if beta {
                    if self.bus.own.beta.is_none() {
                        return Err("That’s a TR-DOS disc, for the Beta 128, whose ROM isn’t MacSpectrum’s to give away. If you have it, choose it in the Hardware window.".into());
                    }
                    self.fit(|f| f.disc = 3);
                } else {
                    self.fit(|f| if !matches!(f.disc, 1 | 2) { f.disc = 1 });
                }
                self.bus.wd.drives[drive & 1].disc = Some(Arc::new(disc));
                if start {
                    self.boot();
                    self.leave_menu();
                    self.type_now(if beta { "RANDOMIZE USR 15616\n\u{1}\u{1}" } else { "RUN\n" });
                    if beta {
                        self.type_now("RUN\n");
                    }
                }
            }
            "microdrive" => {
                let c = Cartridge::open(d)?;
                // Something that starts itself, or else the first program there is.
                let files = c.files();
                let run = files.iter().find(|f| f.0 == "run").or(files.iter().find(|f| micro_kind(&f.1).is_some_and(|k| k.kind == 0))).map(|f| f.0.clone());
                self.fit(|f| f.if1 = true);
                let Slot::Micro(n) = self.slot(drive).or_else(|_| self.slot(0)).and_then(|s| if matches!(s, Slot::Micro(_)) { Ok(s) } else { self.slot(drive + 2) })? else { unreachable!() };
                self.bus.if1.drives[n].cartridge = Some(Arc::new(c));
                if start {
                    self.boot();
                    self.leave_menu();
                    match run {
                        Some(r) if r != "run" || n > 0 => self.type_now(&format!("LOAD *\"m\";{};\"{r}\"\n", n + 1)),
                        Some(_) => self.type_now("RUN\n"),
                        None => self.type_now(&format!("CAT {}\n", n + 1)),
                    }
                }
            }
            "cartridge" => {
                if !matches!(d.len(), 0x4000 | 0x2000) {
                    return Err("An Interface 2 cartridge is 16K.".into());
                }
                self.bus.own.cartridge = Some(Arc::new(d.to_vec()));
                self.rom_changed();
                self.power_cycle();
            }
            "basic" => {
                let t = String::from_utf8_lossy(d);
                // (So it's still what it was if there's something wrong with it.)
                zxbasic::tokenise(&t, self.bus.is_128())?;
                if start {
                    self.boot();
                }
                let n = self.set_program(&t)?;
                if start {
                    self.type_now("RUN\n");
                }
                return Ok(json!({"lines": n}));
            }
            "screen" => {
                for (i, v) in d[..6912].iter().enumerate() {
                    self.bus.poke(0x4000 + i as u16, *v);
                }
            }
            _ => {
                let at = a["address"].as_u64().unwrap_or(32768) as u32;
                if d.len() as u32 + at > 0x10000 {
                    return Err("That doesn’t fit in memory there.".into());
                }
                if start {
                    self.start_code(&[(at, d)], a["entry"].as_u64().unwrap_or(at as u64) as u32);
                } else {
                    for (i, v) in d.iter().enumerate() {
                        self.bus.poke((at as usize + i) as u16, *v);
                    }
                }
            }
        }
        Ok(json!({}))
    }
    fn start_code(&mut self, parts: &[(u32, &[u8])], entry: u32) {
        self.boot();
        self.leave_menu();
        for (at, d) in parts {
            for (i, v) in d.iter().enumerate() {
                self.bus.poke((*at as usize + i) as u16, *v);
            }
        }
        // As USR would call it: the address in BC, and a way back to BASIC.
        let lowest = parts.iter().map(|p| p.0 as u16).min().unwrap_or(0);
        if (0x5D00..self.cpu.sp).contains(&lowest) {
            // (Out of the way of the stack, as CLEAR would.)
            self.cpu.sp = self.cpu.sp.min(lowest);
        }
        self.cpu.set_pair(z80::B, entry as u16);
        let sp = self.cpu.sp.wrapping_sub(2);
        let back = self.cpu.pc.to_le_bytes();
        self.bus.poke(sp, back[0]);
        self.bus.poke(sp.wrapping_add(1), back[1]);
        (self.cpu.sp, self.cpu.pc, self.cpu.halted) = (sp, entry as u16, false);
    }
    fn deck(&mut self) -> Option<&mut Deck> {
        // (Playing it by hand, it doesn't stop by itself.)
        self.bus.started = false;
        Some(&mut self.bus.tape)
    }
    fn drive(&mut self, a: &Value) -> Answer {
        let n = match &a["drive"] {
            Value::String(s) => match s.to_lowercase().trim_end_matches(':') { "a" => 0, "b" => 1, s => s.parse::<usize>().unwrap_or(1).max(1) - 1 },
            v => v.as_u64().unwrap_or(0) as usize,
        };
        if let Some(what) = a["do"].as_str() {
            return self.drive_do(a, &what.to_string(), n);
        }
        let Ok(s) = self.slot(n) else { return Ok(Value::Null) };
        let name = self.drive_name(&s);
        let entry = |e: files::Entry| json!({"name": e.name, "bytes": e.size, "type": e.kind.map_or(if e.note.is_empty() { "File".into() } else { e.note.clone() }, |k| k.describe()), "kind": e.kind.map(|k| k.kind), "first": e.kind.map(|k| k.first)});
        if let Slot::Micro(n) = s {
            let Some(c) = &self.bus.if1.drives[n].cartridge else { return Ok(Value::Null) };
            let l: Vec<Value> = c.files().into_iter().map(|(n, d)| {
                let k = micro_kind(&d);
                json!({"name": n, "bytes": d.len() - if k.is_some() { 9 } else { 0 }, "type": k.map_or("File".into(), |k| k.describe()), "kind": k.map(|k| k.kind), "first": k.map(|k| k.first)})
            }).collect();
            return Ok(json!({"drive": name, "media": "microdrive", "title": c.title(), "protected": c.protected, "writes": c.writes, "free": c.free(), "files": l, "extension": "mdr"}));
        }
        let plus3 = matches!(s, Slot::Fdc(_));
        let Some(d) = self.disc(&s) else { return Ok(Value::Null) };
        let (l, free) = if plus3 { files::cpm_list(d).map_or((vec![], None), |l| (l.0, Some(l.1))) } else if self.bus.fitted.disc == 3 { (files::trd_list(d), None) } else { (files::mgt_list(d), None) };
        Ok(json!({"drive": name, "media": "disc", "title": "", "protected": d.protected, "writes": d.writes, "free": free, "sides": d.sides, "tracks": d.tracks.len() / d.sides, "files": l.into_iter().map(entry).collect::<Vec<_>>(), "extension": if plus3 { "dsk" } else if self.bus.fitted.disc == 3 { "trd" } else { "mgt" }}))
    }
    fn drive_writes(&self, n: usize) -> u64 {
        match self.slot(n) {
            Ok(Slot::Micro(n)) => self.bus.if1.drives[n].cartridge.as_ref().map_or(0, |c| c.writes),
            Ok(s) => self.disc(&s).map_or(0, |d| d.writes),
            Err(_) => 0,
        }
    }
    fn drive_image(&self, n: usize) -> Option<Vec<u8>> {
        match self.slot(n).ok()? {
            Slot::Micro(n) => self.bus.if1.drives[n].cartridge.as_ref().map(|c| c.save()),
            s @ Slot::Fdc(_) => self.disc(&s).map(|d| d.save()),
            s => self.disc(&s).map(|d| if self.bus.fitted.disc == 3 { wd::to_plain(d, 16, 256, 1, false) } else { wd::to_plain(d, 10, 512, 1, false) }),
        }
    }
    fn save_snapshot(&mut self, ext: &str) -> Result<Vec<u8>, String> {
        let b = &self.bus;
        if ext == "scr" {
            return Ok(b.mem[b.screen..b.screen + 6912].to_vec());
        }
        let banks: Vec<u8> = match b.model { _ if b.is_128() => (0..8).collect(), Model::Spectrum16 => vec![5], _ => vec![5, 2, 0] };
        let ay = b.has_ay().then_some((b.psg.regs, b.psg.selected));
        let s = snapshot::Snapshot { cpu: self.cpu.clone(), border: b.video.border, port_7ffd: b.port_7ffd, port_1ffd: b.port_1ffd, ay, banks: banks.into_iter().map(|n| (n, b.mem[n as usize * 0x4000..][..0x4000].to_vec())).collect(), t: b.t, is_128: b.is_128() };
        snapshot::save(ext, &s, b.model)
    }

    fn save_state(&mut self) -> Vec<u8> {
        let now = self.bus.now();
        self.bus.sound_to(now);
        let mut s = State::saver();
        s.bytes(&mut MAGIC.to_vec());
        self.sync(&mut s);
        s.finish()
    }
    fn load_state(&mut self, d: &[u8]) -> Result<(), String> {
        if !d.starts_with(MAGIC) {
            return Err("That state’s from another version of MacSpectrum.".into());
        }
        // A damaged one shouldn't leave the machine half changed.
        let before = self.save_state();
        if !self.restore(&d[MAGIC.len()..]) {
            self.restore(&before[MAGIC.len()..]);
            return Err("That state’s damaged.".into());
        }
        Ok(())
    }
    fn parts(&self) -> Parts {
        let b = &self.bus;
        let any = |r: &Option<Rom>| r.clone().map(|r| r as Arc<dyn std::any::Any + Send + std::marker::Sync>);
        let mut p: Parts = vec![any(&b.own.main), any(&b.own.cartridge), any(&b.own.multiface), any(&b.own.beta), b.tape.tape.clone().map(|t| t as _)];
        for d in b.fdc.drives.iter().map(|d| &d.disc).chain(b.wd.drives.iter().map(|d| &d.disc)) {
            p.push(d.clone().map(|d| d as _));
        }
        p.extend(b.if1.drives.iter().map(|d| d.cartridge.clone().map(|c| c as _)));
        p
    }
    fn set_parts(&mut self, p: &Parts) {
        fn part<T: Send + std::marker::Sync + 'static>(p: &Parts, i: usize) -> Option<Arc<T>> {
            p.get(i)?.clone()?.downcast::<T>().ok()
        }
        let b = &mut self.bus;
        let own = OwnRoms { main: part(p, 0), cartridge: part(p, 1), multiface: part(p, 2), beta: part(p, 3) };
        b.tape.tape = part(p, 4);
        for i in 0..2 {
            b.fdc.drives[i].disc = part(p, 5 + i);
            b.wd.drives[i].disc = part(p, 7 + i);
        }
        for i in 0..8 {
            b.if1.drives[i].cartridge = part(p, 9 + i);
        }
        let same = |a: &Option<Rom>, b: &Option<Rom>| match (a, b) { (Some(a), Some(b)) => Arc::ptr_eq(a, b), (None, None) => true, _ => false };
        if !(same(&own.main, &b.own.main) && same(&own.cartridge, &b.own.cartridge) && same(&own.multiface, &b.own.multiface) && same(&own.beta, &b.own.beta)) {
            b.own = own;
            self.rom_changed();
        }
    }

    fn net_out(&self) -> bool {
        self.bus.if1.net_out
    }
    fn set_net_in(&mut self, l: bool) {
        let now = self.now();
        let i = &mut self.bus.if1;
        if i.hold && i.net_in && !l {
            i.fell = now;
        }
        i.net_in = l;
    }
}
