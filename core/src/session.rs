//! A computer with its debugger, its last minute, and its symbols: what an
//! app, an agent or the command line drives. Anything that isn't needed
//! every frame is a named command, in and out as JSON.

use crate::computer::{build, Answer, Computer, Input, Model, Parts, Printed, Roms, Stop, INPUT, MODELS};
use crate::debug::{Breakpoint, Debugger, Goal, Kind, Reason, View, KINDS};
use crate::disasm::Instruction;
use crate::rewind::Rewinder;
use crate::symbols::Symbols;
use crate::media::extension;
use crate::{asm, expr, keys, media};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

struct Kept {
    model: Model,
    state: Vec<u8>,
    parts: Parts,
    at: u64,
}

pub struct Session {
    pub c: Box<dyn Computer>,
    pub roms: Roms,
    pub debug: Debugger,
    pub rewind: Rewinder,
    pub symbols: Symbols,
    snapshots: BTreeMap<String, Kept>,
}

const STATE: &[u8] = b"MACSPECTRUM\x01";

impl Session {
    pub fn new(roms: Roms, model: Model) -> Result<Session, String> {
        let c = build(model, &roms)?;
        let mut symbols = Symbols::default();
        symbols.set_system(c.system_symbols());
        Ok(Session { c, roms, debug: Debugger::default(), rewind: Rewinder::default(), symbols, snapshots: BTreeMap::new() })
    }

    /// Swaps it for another model, switched on. Breakpoints and the user's symbols stay, and so do its settings.
    pub fn set_model(&mut self, model: Model) -> Result<(), String> {
        let settings = self.c.settings(&Value::Null);
        self.c = build(model, &self.roms)?;
        self.c.settings(&settings);
        self.symbols.set_system(self.c.system_symbols());
        self.debug.cycles.clear();
        self.debug.counts.clear();
        self.debug.profile_on = false;
        self.restarted();
        Ok(())
    }

    /// Runs for up to so many T states, or until a frame ends or the debugger stops it.
    pub fn run(&mut self, cycles: u64) -> Stop {
        let c = &mut *self.c;
        self.rewind.truncate(c.now());
        self.rewind.capture_if_due(c);
        let target = c.now() + cycles;
        if self.debug.active(c) {
            let stop = self.debug.run(c, target, true, &self.symbols);
            if stop == Stop::Debugger {
                // Going on from here doesn't stop here again.
                self.debug.pass = c.now();
                // (What's been drawn so far.)
                c.compose();
            }
            stop
        } else {
            c.run(target, true)
        }
    }

    /// For running with others on a network: before, and then an instruction at a time.
    pub fn begin_slice(&mut self) {
        self.rewind.truncate(self.c.now());
        self.rewind.capture_if_due(&mut *self.c);
    }
    pub fn step_in_slice(&mut self) -> Stop {
        let c = &mut *self.c;
        if !self.debug.active(c) {
            c.step();
            return Stop::Done;
        }
        let target = c.now() + 1;
        let stop = self.debug.run(c, target, false, &self.symbols);
        if stop == Stop::Debugger {
            self.debug.pass = c.now();
            c.compose();
        }
        stop
    }

    pub fn input(&mut self, input: Input) {
        self.rewind.input(&mut *self.c, input);
    }

    /// Something from outside changed the machine: the past before it still leads up to it, but doesn't lead past it.
    fn changed(&mut self) {
        self.rewind.truncate(self.c.now());
        self.rewind.capture(&mut *self.c);
        self.debug.refresh(&mut *self.c);
    }
    /// It's a different machine now: there's no past.
    fn restarted(&mut self) {
        self.rewind.reset();
        self.debug.goal = None;
        self.debug.pass = u64::MAX;
        self.debug.trace.clear();
        self.debug.refresh(&mut *self.c);
    }

    /// Which model a state's of comes first, so any can be loaded into any.
    pub fn save_state(&mut self) -> Vec<u8> {
        let id = self.c.model().info().id;
        let mut d = STATE.to_vec();
        d.push(id.len() as u8);
        d.extend(id.bytes());
        d.extend(self.c.save_state());
        d
    }
    pub fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        if !data.starts_with(STATE) {
            return Err("That isn’t a MacSpectrum state.".into());
        }
        let bad = "That state’s damaged.";
        let n = *data.get(STATE.len()).ok_or(bad)? as usize;
        let id = data.get(STATE.len() + 1..STATE.len() + 1 + n).ok_or(bad)?;
        let model = Model::named(&String::from_utf8_lossy(id)).ok_or("That state’s from a newer MacSpectrum.")?;
        let body = &data[STATE.len() + 1 + n..];
        if model == self.c.model() {
            self.c.load_state(body)?;
        } else {
            let mut c = build(model, &self.roms)?;
            c.load_state(body)?;
            let settings = self.c.settings(&Value::Null);
            c.settings(&settings);
            self.c = c;
            self.symbols.set_system(self.c.system_symbols());
        }
        self.restarted();
        Ok(())
    }

    pub fn peek(&self, a: u32, out: &mut [u8]) {
        for (i, b) in out.iter_mut().enumerate() {
            let at = a.wrapping_add(i as u32);
            // (Memory as the CPU sees it goes round.)
            let space = self.c.address_space();
            *b = self.c.peek(if a < space { at % space } else { at });
        }
    }

    // MARK: Going back

    /// Steps back one instruction.
    fn back(&mut self) -> bool {
        let now = self.c.now();
        let Some(from) = self.rewind.before(now) else { return false };
        let mut last = None;
        self.rewind.replay(&mut *self.c, from, |c| {
            let there = c.now() >= now;
            if !there {
                last = Some(c.now());
            }
            there
        });
        match last {
            Some(at) => self.go_to(at),
            None => {
                self.go_to(now);
                false
            }
        }
    }

    fn go_to(&mut self, at: u64) -> bool {
        let ok = self.rewind.go_to(&mut *self.c, at);
        if ok {
            self.c.compose();
            self.debug.pass = self.c.now();
            self.debug.goal = None;
            self.debug.refresh(&mut *self.c);
        }
        ok
    }

    /// Runs backwards to the last time a breakpoint would have stopped it.
    fn reverse_continue(&mut self) -> Option<Reason> {
        let now = self.c.now();
        let mut end = now;
        while let Some(from) = self.rewind.before(end) {
            let mut found = None;
            let (debug, symbols) = (&self.debug, &self.symbols);
            let mut was = 0;
            self.rewind.replay(&mut *self.c, from, |c| {
                if c.now() >= end {
                    return true;
                }
                if let Some(hit) = debug.would_stop(c, symbols, was) {
                    found = Some((c.now(), hit));
                }
                was = c.pc();
                false
            });
            if let Some((at, (id, text))) = found {
                self.go_to(at);
                return Some(Reason { kind: "breakpoint".into(), text, breakpoint: Some(id) });
            }
            end = self.rewind.snapshots[from].at;
        }
        self.go_to(now);
        None
    }

    // MARK: Starting things

    /// Works out what a file is, and puts it in: starting it if asked, on another model if this one can't.
    fn open(&mut self, a: &Value) -> Answer {
        let path = text(a, "path")?;
        let start = a["start"].as_bool().unwrap_or(true);
        let drive = drive(a);
        let (name, data) = media::read(path, a["member"].as_str())?;
        if let Some(m) = a["model"].as_str() {
            let m = model(m)?;
            if m != self.c.model() {
                self.set_model(m)?;
            }
        }
        let source = extension(&name) == "asm" || extension(&name) == "z80" && media::is_source(&data);
        if source {
            return self.open_source(a, path, &name);
        }
        if let Some(l) = media::suits(&name, &data) {
            if !l.contains(&self.c.model()) {
                if !start {
                    return Err(format!("That’s for the {}.", l[0].info().name));
                }
                self.set_model(l[0])?;
            }
        }
        let kind = self.c.knows(&name, &data).ok_or("MacSpectrum doesn’t know that sort of file.")?;
        let mut v = self.c.insert(&name, &data, drive, start, a)?;
        if start || kind == "snapshot" {
            self.restarted();
        } else {
            self.changed();
        }
        for (k, x) in [("name", json!(name)), ("kind", json!(kind)), ("started", json!(start)), ("model", json!(self.c.model().info().id))] {
            v[k] = x;
        }
        Ok(v)
    }

    fn open_source(&mut self, a: &Value, path: &str, name: &str) -> Answer {
        if self.c.address_space() > 0x10000 {
            self.set_model(Model::Spectrum48)?;
        }
        let p = asm::assemble_file(Path::new(path), &View { c: &*self.c, symbols: &Symbols::default() })?;
        let entry = p.entry.ok_or("There’s no code in it.")? as u32;
        let parts: Vec<(u32, &[u8])> = p.lines.iter().filter(|l| !l.bytes.is_empty()).map(|l| (l.address as u32, &l.bytes[..])).collect();
        self.c.start_code(&parts, entry);
        self.symbols.clear();
        self.symbols.take(&p);
        self.restarted();
        if flag(a, "stopAtStart") {
            self.debug.goal = Some(Goal::At { pc: entry, sp: 0 });
        }
        Ok(json!({"name": name, "started": true, "kind": "source", "model": self.c.model().info().id, "entry": entry, "symbols": p.labels.len(), "bytes": parts.iter().map(|x| x.1.len()).sum::<usize>()}))
    }

    // MARK: Commands

    pub fn command(&mut self, name: &str, a: &Value) -> Answer {
        let c = &mut *self.c;
        match name {
            "status" => Ok(self.status()),
            "registers" => Ok(c.registers()),
            "hardware" => Ok(c.hardware()),
            "set_register" => {
                let v = self.number(a, "value")?;
                let n = text(a, "name")?;
                if !self.c.set_register(n, v) {
                    return Err(format!("There’s no register called “{n}”."));
                }
                self.changed();
                Ok(json!({"name": n, "value": v}))
            }
            "peek" => {
                let at = self.number(a, "address")?;
                let n = (self.number_or(a, "length", 256)? as usize).min(1 << 20);
                let mut b = vec![0; n];
                self.peek(at, &mut b);
                Ok(json!({"address": at, "hex": hex(&b)}))
            }
            "poke" => {
                let at = self.number(a, "address")?;
                let b = self.bytes(a)?;
                if !self.write(at, &b) {
                    return Err("There’s no memory there that can be changed.".into());
                }
                Ok(json!({"address": at, "written": b.len()}))
            }
            "search" => self.search(a),
            "disassemble" => self.disassemble(a),
            "assemble" => {
                if self.c.address_space() > 0x10000 {
                    return Err("MacSpectrum’s assembler is for the Z80.".into());
                }
                let at = self.number(a, "address")? as u16;
                let p = asm::assemble(text(a, "source")?, at, &View { c: &*self.c, symbols: &self.symbols })?;
                let out: Vec<Value> = p.lines.iter().map(|l| json!({"address": l.address, "hex": hex(&l.bytes), "source": l.source})).collect();
                let write = flag(a, "write");
                if write {
                    for l in &p.lines {
                        for (i, b) in l.bytes.iter().enumerate() {
                            self.c.poke(l.address.wrapping_add(i as u16) as u32, *b);
                        }
                    }
                    for (n, at) in &p.labels {
                        self.symbols.add(n, *at as u32);
                    }
                    self.changed();
                }
                let bytes: usize = p.lines.iter().map(|l| l.bytes.len()).sum();
                Ok(json!({"lines": out, "labels": p.labels.iter().map(|l| (l.0.clone(), json!(l.1))).collect::<serde_json::Map<_, _>>(), "bytes": bytes, "written": write}))
            }
            "evaluate" => {
                let v = expr::eval(text(a, "expression")?, &View { c: &*c, symbols: &self.symbols })? as u32;
                Ok(json!({"value": v, "signed": if v < 0x10000 { v as u16 as i16 as i32 } else { v as i32 }, "symbol": self.symbols.describe(v)}))
            }
            "call_stack" => {
                let frames = c.call_stack();
                Ok(frames.iter().map(|f| {
                    let l = self.symbols.line(f.pc);
                    json!({"pc": f.pc, "sp": f.sp, "function": f.function, "called": if f.function > 0 { self.symbols.name(f.function) } else { String::new() }, "name": self.symbols.describe(f.pc), "file": l.map(|l| l.0), "line": l.map(|l| l.1)})
                }).collect())
            }
            "breakpoints" => Ok(self.debug.breakpoints.iter().map(|b| self.describe(b)).collect()),
            "add_breakpoint" => self.add_breakpoint(a),
            "update_breakpoint" => {
                let id = a["id"].as_u64().ok_or("Which one? It needs an “id”.")? as u32;
                self.check(a)?;
                let b = self.debug.breakpoints.iter_mut().find(|b| b.id == id).ok_or(format!("There’s no breakpoint {id}."))?;
                set(b, a);
                self.debug.refresh(&mut *self.c);
                let b = self.debug.breakpoints.iter().find(|b| b.id == id).unwrap();
                Ok(self.describe(b))
            }
            "delete_breakpoint" => {
                let before = self.debug.breakpoints.len();
                match a["id"].as_u64() {
                    Some(id) => self.debug.breakpoints.retain(|b| b.id != id as u32),
                    None if flag(a, "all") => self.debug.breakpoints.clear(),
                    None => return Err("Which one? It needs an “id”, or “all”.".into()),
                }
                self.debug.refresh(&mut *self.c);
                Ok(json!({"deleted": before - self.debug.breakpoints.len()}))
            }
            "step" => self.step(a),
            "cancel_step" => {
                self.debug.goal = None;
                Ok(Value::Null)
            }
            "stop_reason" => Ok(self.debug.reason.as_ref().map_or(Value::Null, reason)),
            "back" => {
                let n = self.number_or(a, "count", 1)?.clamp(1, 1000);
                let mut done = 0;
                while done < n && self.back() {
                    done += 1;
                }
                if done == 0 {
                    return Err("There’s nothing further back.".into());
                }
                Ok(self.place())
            }
            "reverse_continue" => match self.reverse_continue() {
                Some(r) => {
                    let mut p = self.place();
                    p["reason"] = reason(&r);
                    Ok(p)
                }
                None => Err("None of the breakpoints was met in the time there is to go back over.".into()),
            },
            "rewind" => {
                let s = a["seconds"].as_f64().unwrap_or(1.0).max(0.0);
                let at = c.now().saturating_sub((s * c.hz() as f64) as u64);
                let at = at.max(self.rewind.oldest().ok_or("There’s nothing to go back to.")?);
                self.go_to(at);
                Ok(self.place())
            }
            "go_to" => {
                let at = a["at"].as_u64().ok_or("It needs a time, “at”.")?;
                if !self.go_to(at) {
                    return Err("That’s too long ago.".into());
                }
                Ok(self.place())
            }
            "timeline" => {
                let s: Vec<u64> = self.rewind.snapshots.iter().map(|s| s.at).collect();
                Ok(json!({"now": c.now(), "snapshots": s, "bytes": self.rewind.bytes(), "hz": c.hz()}))
            }
            "trace" => self.trace(a),
            "profile" => self.profile(a),
            "log" => {
                let since = a["since"].as_u64().unwrap_or(0);
                let hz = c.hz() as f64;
                let lines: Vec<Value> = self.debug.log.iter().filter(|l| l.number > since).map(|l| json!({"number": l.number, "seconds": l.at as f64 / hz, "text": l.text})).collect();
                Ok(json!({"lines": lines, "last": self.debug.log_total}))
            }
            "clear_log" => {
                self.debug.log.clear();
                Ok(Value::Null)
            }
            // Characters, and a ZX Printer's rows of dots, in the order they came.
            "printer" => {
                let from = a["since"].as_u64().unwrap_or(0);
                let p = c.printer();
                let kept = p.total - p.kept.len() as u64;
                let l = &p.kept[(from.clamp(kept, p.total) - kept) as usize..];
                let bytes: Vec<u8> = l.iter().filter_map(|x| if let Printed::Byte(b) = x { Some(*b) } else { None }).collect();
                let dots: String = l.iter().filter_map(|x| if let Printed::Dots(d) = x { Some(hex(d)) } else { None }).collect();
                let t: String = bytes.iter().filter(|c| matches!(c, 10 | 13 | 32..)).map(|c| if *c == 13 { '\n' } else { crate::zxbasic::character(*c) }).collect();
                Ok(json!({"hex": hex(&bytes), "text": t.replace("\n\n", "\n"), "dots": dots, "rows": dots.len() / 64, "total": p.total}))
            }

            // MARK: BASIC
            "screen_text" => {
                let l = c.screen_text();
                Ok(json!({"text": l.join("\n").trim_end(), "columns": l.iter().map(|l| l.chars().count()).max()}))
            }
            "listing" => Ok(json!({"lines": c.listing().iter().map(|l| json!({"number": l.number, "address": l.address, "text": l.text})).collect::<Vec<_>>(), "current": c.basic_line().unwrap_or(0), "statement": c.statement().map(|t| t.number)})),
            "set_listing" => {
                if c.basic_line().is_some() || flag(a, "restart") {
                    boot(c);
                }
                let n = c.set_listing(text(a, "text")?)?;
                if flag(a, "run") {
                    let t = format!("{}\n", c.run_command());
                    c.type_text(&t);
                }
                self.changed();
                Ok(json!({"lines": n}))
            }
            "variables" => Ok(c.variables().iter().map(|v| json!({"name": v.name, "value": v.value, "address": v.address, "kind": v.kind})).collect()),
            "type" => {
                c.type_text(text(a, "text")?);
                self.changed();
                Ok(Value::Null)
            }
            "stop_typing" => {
                c.stop_typing();
                self.changed();
                Ok(Value::Null)
            }
            "keys" => {
                // Held until this is next called.
                let family = c.model().info().family;
                let mut k = [0u8; INPUT];
                for n in a["keys"].as_array().unwrap_or(&vec![]) {
                    let n = n.as_str().unwrap_or("");
                    let codes = keys::named(family, n).ok_or(format!("There’s no “{n}” key. They’re: {}.", keys::keys(family).iter().map(|k| k.0).collect::<Vec<_>>().join(", ")))?;
                    for at in codes {
                        k[*at as usize >> 4] |= 1 << (at & 7);
                    }
                }
                self.input(k);
                Ok(Value::Null)
            }
            // Moves the mouse by some of its steps, and holds its buttons.
            "mouse" => {
                let mut i = c.input();
                let by = |k: &str| a[k].as_i64().unwrap_or(0) as u8;
                i[crate::computer::MOUSE_X] = i[crate::computer::MOUSE_X].wrapping_add(by("x"));
                i[crate::computer::MOUSE_Y] = i[crate::computer::MOUSE_Y].wrapping_add(by("y"));
                i[crate::computer::BUTTONS] = flag(a, "left") as u8 | (flag(a, "right") as u8) << 1;
                self.input(i);
                Ok(Value::Null)
            }

            // MARK: Symbols
            "load_symbols" => {
                if flag(a, "replace") {
                    self.symbols.clear();
                }
                let n = self.symbols.load(Path::new(text(a, "path")?))?;
                Ok(json!({"symbols": n, "total": self.symbols.len()}))
            }
            "clear_symbols" => {
                self.symbols.clear();
                Ok(Value::Null)
            }
            "add_symbol" => {
                let at = self.number(a, "address")?;
                self.symbols.add(text(a, "name")?, at);
                Ok(json!({"address": at}))
            }
            "find_symbols" => {
                let max = self.number_or(a, "max", 100)? as usize;
                Ok(self.symbols.search(a["text"].as_str().unwrap_or(""), max).iter().map(|s| json!({"name": s.0, "address": s.1})).collect())
            }
            "source_line" => {
                let at = self.number(a, "address")?;
                Ok(self.symbols.line(at).map_or(Value::Null, |(f, l)| json!({"file": f, "line": l})))
            }
            "line_address" => {
                let l = self.symbols.line_address(text(a, "file")?, self.number(a, "line")?);
                Ok(l.map_or(Value::Null, |(at, line)| json!({"address": at, "line": line})))
            }
            "source_files" => Ok(json!(self.symbols.files)),

            // MARK: The machine
            "power_cycle" => {
                c.power_cycle();
                self.restarted();
                Ok(self.place())
            }
            "reset" => {
                c.reset();
                self.restarted();
                Ok(self.place())
            }
            "models" => Ok(models()),
            "machine" => {
                let m = c.model().info();
                let mut v = c.configuration();
                (v["model"], v["modelName"], v["family"]) = (json!(m.id), json!(m.name), json!(m.family.id()));
                Ok(v)
            }
            "options_fitted" => Ok(c.options()),
            // "model" swaps it for another; the rest is what's fitted, by the ids in "options_fitted".
            "set_machine" => {
                let mut fresh = false;
                if let Some(m) = a["model"].as_str() {
                    let m = model(m)?;
                    if m != c.model() {
                        self.set_model(m)?;
                        fresh = true;
                    }
                }
                let mut rest = a.clone();
                if let Some(o) = rest.as_object_mut() {
                    o.remove("model");
                }
                if self.c.configure(&rest)? && !fresh {
                    self.restarted();
                } else {
                    self.changed();
                }
                self.command("machine", &Value::Null)
            }
            "regions" => Ok(c.regions().iter().map(|r| json!({"name": r.name, "start": r.start, "length": r.length, "writable": r.writable})).collect()),
            "open" => self.open(a),
            "tape" => {
                let hz = c.hz();
                let d = c.deck().ok_or("This machine has no tape deck.")?;
                match a["do"].as_str() {
                    Some("play") => {
                        if d.tape.is_none() {
                            return Err("There’s no tape in.".into());
                        }
                        (d.playing, d.recording) = (true, false);
                    }
                    Some("stop") => d.playing = false,
                    Some("rewind") => d.seek(0),
                    Some("seek") => d.seek((a["seconds"].as_f64().unwrap_or(0.0).max(0.0) * hz as f64) as u64),
                    Some("eject") => d.insert(None),
                    Some("record") => {
                        (d.tape, d.playing) = (None, false);
                        d.record(true);
                    }
                    Some("finish") => {
                        let t = d.finish_recording(hz).ok_or("Nothing’s been saved to it.")?;
                        if let Some(p) = a["path"].as_str() {
                            std::fs::write(p, &t).map_err(|e| e.to_string())?;
                        }
                        d.insert(Some(std::sync::Arc::new(crate::tape::Tape::open(&t, hz)?)));
                        d.playing = false;
                    }
                    Some(x) => return Err(format!("A tape can’t “{x}”: play, stop, rewind, seek, eject, record or finish.")),
                    None => {}
                }
                let mut v = tape_deck(d, hz);
                if let Some(t) = &d.tape {
                    v["contents"] = tape(t, hz);
                }
                if a["do"].is_string() {
                    self.changed();
                }
                Ok(v)
            }
            "disc" => {
                let v = c.drive(a)?;
                if a["do"].is_string() {
                    self.changed();
                }
                Ok(v)
            }
            "save_snapshot" => {
                let p = text(a, "path")?;
                std::fs::write(p, c.save_snapshot(&extension(p))?).map_err(|e| e.to_string())?;
                Ok(Value::Null)
            }
            "options" => {
                if let Some(v) = a["rewind"].as_bool() {
                    self.rewind.enabled = v;
                    if !v {
                        self.rewind.reset();
                    }
                }
                let mut v = self.c.settings(a);
                v["rewind"] = json!(self.rewind.enabled);
                Ok(v)
            }
            "keep" => {
                let n = a["name"].as_str().unwrap_or("snapshot").to_string();
                let (model, parts, at) = (c.model(), c.parts(), c.now());
                let state = self.save_state();
                self.snapshots.insert(n.clone(), Kept { model, state, parts, at });
                Ok(json!({"name": n, "seconds": self.seconds()}))
            }
            "restore" => {
                let n = a["name"].as_str().unwrap_or("snapshot");
                let k = self.snapshots.get(n).ok_or(format!("There’s no snapshot called “{n}”."))?;
                let (state, parts, model) = (k.state.clone(), k.parts.clone(), k.model);
                if model != self.c.model() {
                    self.set_model(model)?;
                }
                self.c.set_parts(&parts);
                self.load_state(&state)?;
                Ok(self.place())
            }
            "snapshots" => {
                let hz = c.hz() as f64;
                Ok(self.snapshots.iter().map(|(n, k)| json!({"name": n, "model": k.model.info().id, "seconds": k.at as f64 / hz})).collect())
            }
            _ => Err(format!("There’s no “{name}” command.")),
        }
    }

    pub fn seconds(&self) -> f64 {
        self.c.now() as f64 / self.c.hz() as f64
    }

    fn status(&mut self) -> Value {
        let machine = self.command("machine", &Value::Null).unwrap_or_default();
        let c = &mut *self.c;
        let hz = c.hz();
        let deck = c.deck().map(|d| tape_deck(d, hz));
        let printed = c.printer().total;
        json!({
            "seconds": c.now() as f64 / hz as f64, "cycles": c.now(), "frame": c.picture().number, "pc": c.pc(), "place": self.symbols.describe(c.pc()),
            "machine": machine, "tape": deck, "typing": c.is_typing(), "printed": printed, "basicLine": c.basic_line().unwrap_or(0),
            "drives": (0..2).map(|i| c.drive(&json!({"drive": i})).unwrap_or(Value::Null)).collect::<Vec<_>>(),
            "breakpoints": self.debug.breakpoints.len(), "symbols": self.symbols.len(),
            "canRewindSeconds": self.rewind.oldest().map_or(0.0, |o| (c.now().saturating_sub(o)) as f64 / hz as f64),
        })
    }

    fn instruction(&self, at: u32) -> Instruction {
        self.c.instruction(at, &|a| self.symbols.exact(a).map(String::from))
    }

    /// Where it's stopped, for the ends of steps.
    fn place(&self) -> Value {
        let c = &*self.c;
        let pc = c.pc();
        let l = self.symbols.line(pc);
        json!({"pc": pc, "place": self.symbols.describe(pc), "instruction": self.instruction(pc).text, "seconds": self.seconds(), "cycles": c.now(), "frame": c.picture().number, "basicLine": c.basic_line().unwrap_or(0), "statement": c.statement().map(|t| t.number), "file": l.map(|l| l.0), "line": l.map(|l| l.1)})
    }

    /// A number, or an expression that makes one.
    fn number(&self, a: &Value, key: &str) -> Result<u32, String> {
        match &a[key] {
            Value::Number(n) => n.as_i64().map(|v| v as u32).ok_or(format!("“{key}” should be a whole number.")),
            Value::String(s) => Ok(expr::eval(s, &View { c: &*self.c, symbols: &self.symbols })? as u32),
            _ => Err(format!("It needs “{key}”.")),
        }
    }
    fn number_or(&self, a: &Value, key: &str, or: u32) -> Result<u32, String> {
        if a[key].is_null() { Ok(or) } else { self.number(a, key) }
    }

    /// Bytes as `hex`, `text`, or a `value` of a `size`.
    fn bytes(&self, a: &Value) -> Result<Vec<u8>, String> {
        if let Some(h) = a["hex"].as_str() {
            return unhex(h).ok_or("That isn’t hex bytes.".into());
        }
        if let Some(t) = a["text"].as_str() {
            return Ok(t.chars().map(|c| if c == '£' { 0x60 } else { c as u32 as u8 }).collect());
        }
        let v = self.number(a, "value").map_err(|_| "It needs “hex”, “text” or a “value”.")?;
        let n = self.number_or(a, "size", if v > 0xFFFF { 4 } else if v > 255 { 2 } else { 1 })?;
        if !matches!(n, 1 | 2 | 4) {
            return Err("The size can be 1, 2 or 4 bytes.".into());
        }
        // (The QL has the high byte first.)
        Ok(if self.c.address_space() > 0x10000 { v.to_be_bytes()[4 - n as usize..].to_vec() } else { v.to_le_bytes()[..n as usize].to_vec() })
    }

    pub fn write(&mut self, at: u32, b: &[u8]) -> bool {
        let ok = b.iter().enumerate().fold(true, |ok, (i, v)| ok & self.c.poke(at.wrapping_add(i as u32), *v));
        self.changed();
        ok
    }

    /// Looks through all the RAM there is.
    fn search(&self, a: &Value) -> Answer {
        let want = self.bytes(a)?;
        if want.is_empty() {
            return Err("What for?".into());
        }
        let max = self.number_or(a, "max", 100)? as usize;
        let c = &*self.c;
        let here = |at: u32| want.iter().enumerate().all(|(i, v)| c.peek(at.wrapping_add(i as u32)) == *v);
        let mut found: Vec<u32> = if let Some(l) = a["within"].as_array() {
            // Narrowing down an earlier search.
            l.iter().filter_map(|x| x.as_u64()).map(|x| x as u32).filter(|x| here(*x)).collect()
        } else {
            let space = c.address_space();
            let mut l: Vec<u32> = (0..space).filter(|a| c.peek(*a) == want[0] && !c.is_rom(*a) && here(*a)).collect();
            // What's paged out just now, too.
            for r in c.regions().iter().filter(|r| r.writable && r.start >= space) {
                l.extend((r.start..r.start + r.length).filter(|a| here(*a)));
            }
            l
        };
        let total = found.len();
        found.truncate(max);
        Ok(json!({"addresses": found, "total": total}))
    }

    fn disassemble(&self, a: &Value) -> Answer {
        let c = &*self.c;
        let target = self.number_or(a, "address", c.pc())?;
        let mut at = target;
        let before = self.number_or(a, "before", 0)?.min(4096) as usize;
        let count = self.number_or(a, "count", 32)?.min(4096) as usize;
        let space = c.address_space();
        if before > 0 {
            // Instructions are of any length: start well before, and it falls into step.
            let mut starts = vec![];
            let mut p = target.saturating_sub(before as u32 * if space > 0x10000 { 6 } else { 3 } + 12);
            if space > 0x10000 {
                p &= !1;
            }
            while p < target {
                starts.push(p);
                p += self.instruction(p).bytes.len().max(1) as u32;
            }
            at = starts.get(starts.len().saturating_sub(before)).copied().unwrap_or(target);
        }
        let mut last = None;
        let mut out: Vec<Value> = vec![];
        for _ in 0..count {
            let i = self.instruction(at);
            let mut n = i.bytes.len().max(1) as u32;
            let mut v = json!({"address": at, "hex": hex(&i.bytes), "current": at == c.pc(), "text": i.text});
            // (If it never fell into step, make it.)
            if before > 0 && at < target && target - at < n {
                n = target - at;
                v["text"] = json!(format!("db {}", i.bytes[..n as usize].iter().map(|b| format!("${b:02X}")).collect::<Vec<_>>().join(",")));
                v["hex"] = json!(hex(&i.bytes[..n as usize]));
            }
            if c.is_rom(at) {
                v["rom"] = json!(c.place(at));
            }
            if let Some(s) = self.symbols.exact(at) {
                v["symbol"] = json!(s);
            }
            if let Some(l) = self.symbols.line(at) {
                if last != Some(l) {
                    v["file"] = json!(l.0);
                    v["line"] = json!(l.1);
                }
                last = Some(l);
            }
            if let Some(t) = i.target {
                v["target"] = json!(t);
            }
            if let Some(b) = self.debug.breakpoints.iter().find(|b| b.kind == Kind::Execute && at.wrapping_sub(b.address) < b.length) {
                v["breakpoint"] = json!(b.id);
                v["breakpointEnabled"] = json!(b.enabled);
            }
            if self.debug.counts.get(at as usize).is_some_and(|n| *n > 0) {
                v["count"] = json!(self.debug.counts[at as usize]);
                v["cycles"] = json!(self.debug.cycles[at as usize]);
            }
            if at == c.pc() {
                if let Some(n) = self.note(&i.text) {
                    v["note"] = json!(n);
                }
            }
            out.push(v);
            at = (at + n) % space.max(1);
        }
        Ok(json!(out))
    }

    /// What's in the memory an instruction's about to use.
    fn note(&self, t: &str) -> Option<String> {
        if self.c.address_space() > 0x10000 {
            return None;
        }
        let (from, to) = (t.find('(')?, t.find(')')?);
        let inner = &t[from + 1..to];
        if t.starts_with("out") || t.starts_with("in ") {
            let bc = self.c.register("bc")?;
            return if inner == "c" { Some(format!("port ${bc:04X}: {}", self.c.port_name(bc))) } else { None };
        }
        let a = expr::eval(inner, &View { c: &*self.c, symbols: &self.symbols }).ok()? as u32 & 0xFFFF;
        Some(format!("${a:04X} = ${:02X}", self.c.peek(a)))
    }

    /// Conditions are tried once, so mistakes show now and not later.
    fn check(&self, a: &Value) -> Result<(), String> {
        match a["condition"].as_str() {
            Some(s) if !s.is_empty() => {
                let r = expr::eval(s, &View { c: &*self.c, symbols: &self.symbols });
                r.map(|_| ()).or_else(|e| if e.contains("zero") { Ok(()) } else { Err(e) })
            }
            _ => Ok(()),
        }
    }

    fn add_breakpoint(&mut self, a: &Value) -> Answer {
        let k = a["kind"].as_str().unwrap_or("execute");
        let kind = KINDS.iter().find(|x| x.0 == k).map(|x| x.1).ok_or(format!("“{k}” isn’t a kind of breakpoint: {}.", KINDS.map(|k| k.0).join(", ")))?;
        self.check(a)?;
        let address = match kind {
            Kind::Interrupt | Kind::Error => 0,
            Kind::Basic => {
                let n = self.number(a, if a["address"].is_null() { "line" } else { "address" })?;
                if n == 0 || n > 0xFFFF {
                    return Err("Which line?".into());
                }
                n
            }
            _ => match (a["file"].as_str(), a["line"].as_u64()) {
                (Some(f), Some(l)) => self.symbols.line_address(f, l as u32).ok_or(format!("No code came from line {l} of {f}."))?.0,
                _ => self.number(a, "address")?,
            },
        };
        if address >= self.c.address_space() {
            return Err(format!("Addresses go up to ${:X}.", self.c.address_space() - 1));
        }
        let length = self.number_or(a, "length", 1)?;
        let id = {
            let b = self.debug.add(kind, address, length);
            set(b, a);
            b.id
        };
        self.debug.refresh(&mut *self.c);
        let b = self.debug.breakpoints.iter().find(|b| b.id == id).unwrap();
        Ok(self.describe(b))
    }

    fn describe(&self, b: &Breakpoint) -> Value {
        let kind = KINDS.iter().find(|k| k.1 == b.kind).unwrap().0;
        let at = b.address;
        let place = match b.kind {
            Kind::Interrupt => "any interrupt".into(),
            Kind::Error => "any BASIC error".into(),
            Kind::Basic => format!("line {}", b.address),
            Kind::In | Kind::Out => format!("port ${at:04X} ({})", self.c.port_name(at)),
            _ => self.symbols.name(at),
        };
        let l = if b.kind == Kind::Execute { self.symbols.line(at) } else { None };
        json!({
            "id": b.id, "kind": kind, "address": b.address, "length": b.length, "place": place, "condition": b.condition, "log": b.log, "ignore": b.ignore,
            "hits": b.hits, "enabled": b.enabled, "file": l.map(|l| l.0), "line": l.map(|l| l.1),
        })
    }

    /// Sets what to run to. The machine then has to be run: it stops when it's there.
    fn step(&mut self, a: &Value) -> Answer {
        let c = &*self.c;
        let (pc, sp) = (c.pc(), c.sp());
        let n = self.number_or(a, "count", 1)?.max(1) as u64;
        let line = self.symbols.line(pc).map(|(f, l)| (f.to_string(), l));
        let i = self.instruction(pc);
        let goal = match a["kind"].as_str().unwrap_or("into") {
            "into" => Goal::Instructions(n),
            "over" if i.is_call => Goal::At { pc: pc + i.bytes.len() as u32, sp },
            "over" => Goal::Instructions(1),
            "out" => {
                let stack = c.call_stack();
                let f = stack.get(1).ok_or("It’s not clear where this returns to.")?;
                Goal::Out(f.sp)
            }
            "frame" => Goal::Frame(c.picture().number + n),
            "scanline" => {
                let line = match a["line"].as_u64() {
                    Some(l) => l as u32,
                    None => c.scanline() + n as u32,
                };
                Goal::Scanline(line % c.scanlines(), c.now())
            }
            "interrupt" => Goal::Interrupt(c.interrupts()),
            k @ ("basic" | "basic_over" | "basic_out") => {
                if c.basic_line().is_none() {
                    return Err("BASIC isn’t running a program.".into());
                }
                Goal::Basic { depth: match k {
                    "basic" => u32::MAX,
                    "basic_over" => c.basic_depth(),
                    _ => c.basic_depth().checked_sub(1).ok_or("It isn’t in a subroutine.")?,
                } }
            }
            "to" => Goal::At { pc: self.number(a, "address")?, sp: 0 },
            k @ ("line" | "line_over") => match line {
                Some((file, line)) => Goal::Line { file, line, over: k == "line_over", away: None },
                None => return self.step(&json!({"kind": if k == "line" { "into" } else { "over" }})),
            },
            k => return Err(format!("“{k}” isn’t a kind of step.")),
        };
        self.debug.goal = Some(goal);
        self.debug.pass = self.c.now();
        Ok(Value::Null)
    }

    fn trace(&mut self, a: &Value) -> Answer {
        if let Some(on) = a["on"].as_bool() {
            if on && !self.debug.trace_on {
                self.debug.trace.clear();
            }
            self.debug.trace_on = on;
        }
        let n = self.number_or(a, "count", 100)? as usize;
        let d = &self.debug;
        let lines: Vec<Value> = d.trace.iter().skip(d.trace.len().saturating_sub(n)).map(|t| {
            json!({"address": t.pc, "hex": hex(&t.op[..t.length as usize]), "cycle": t.at, "text": t.text, "place": self.symbols.describe(t.pc), "registers": t.registers})
        }).collect();
        Ok(json!({"on": d.trace_on, "lines": lines, "kept": d.trace.len()}))
    }

    fn profile(&mut self, a: &Value) -> Answer {
        if flag(a, "clear") {
            self.debug.clear_profile(self.c.address_space());
        }
        if let Some(on) = a["on"].as_bool() {
            self.debug.set_profile(on, self.c.address_space());
        }
        let d = &self.debug;
        let total: u64 = d.cycles.iter().sum();
        let max = self.number_or(a, "max", 40)? as usize;
        // By routine: each symbol's, or without symbols, each 256 bytes.
        let mut by: BTreeMap<u32, (u64, u64, String)> = BTreeMap::new();
        for (i, &n) in d.cycles.iter().enumerate().filter(|(_, n)| **n > 0) {
            let at = i as u32;
            let (key, name) = match self.symbols.at(at) {
                Some((s, off)) => (at - off, s.to_string()),
                None => (at & !0xFF, format!("${:04X}", at & !0xFF)),
            };
            let e = by.entry(key).or_insert((0, 0, name));
            e.0 += n;
            e.1 += d.counts[i] as u64;
        }
        let mut v: Vec<_> = by.into_iter().collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.1 .0));
        let functions: Vec<Value> = v.iter().take(max).map(|(at, (n, count, name))| json!({
            "address": at, "name": name, "cycles": n, "instructions": count, "percent": *n as f64 * 100.0 / total.max(1) as f64,
        })).collect();
        Ok(json!({"on": d.profile_on, "cycles": total, "functions": functions}))
    }
}

/// Off and on, and through to BASIC being ready.
pub fn boot(c: &mut dyn Computer) {
    c.power_cycle();
    c.set_input([0; INPUT]);
    let to = c.now() + (c.boot_seconds() * c.hz() as f64) as u64;
    c.run(to, false);
    c.sound().output.clear();
}

fn model(n: &str) -> Result<Model, String> {
    Model::named(n).ok_or(format!("“{n}” isn’t a model: {}.", MODELS.iter().map(|m| m.id).collect::<Vec<_>>().join(", ")))
}
pub fn models() -> Value {
    MODELS.iter().map(|m| json!({"id": m.id, "name": m.name, "year": m.year, "family": m.family.id(), "about": m.about})).collect()
}
/// Commands that don't need a machine.
pub fn lone_command(name: &str, a: &Value) -> Answer {
    let family = || a["model"].as_str().map_or(Ok(Model::Spectrum48), model).map(|m| m.info().family);
    match name {
        // What a file is, what's in it, and what it's for.
        "look" => {
            let (n, d) = media::read(text(a, "path")?, a["member"].as_str())?;
            let models = media::suits(&n, &d);
            let mut v = if crate::tape::Tape::is(&d) || extension(&n) == "tap" || crate::tape::is_tap(&d) {
                let mut v = tape(&crate::tape::Tape::open(&d, 3_500_000)?, 3_500_000);
                v["kind"] = json!("tape");
                v
            } else {
                crate::spectrum::look(&n, &d).or_else(|| crate::zx81::look(&n, &d)).or_else(|| crate::ql::look(&n, &d)).ok_or("MacSpectrum doesn’t know that sort of file.")?
            };
            (v["name"], v["models"]) = (json!(n), json!(models.unwrap_or_default().iter().map(|m| m.info().id).collect::<Vec<_>>()));
            Ok(v)
        }
        "models" => Ok(models()),
        // A key can be several of the machine's at once, as DELETE is CAPS SHIFT and 0.
        "keys" => Ok(keys::keys(family()?).iter().map(|k| json!({"name": k.0, "codes": k.1})).collect::<Value>()),
        "character" => {
            let f = family()?;
            Ok(json!(text(a, "text")?.chars().map(|c| keys::for_character(f, c).map(|k| json!({"codes": k}))).collect::<Vec<_>>()))
        }
        _ => Err(format!("There’s no “{name}” command.")),
    }
}

pub fn tape_deck(d: &crate::tape::Deck, hz: u64) -> Value {
    let hz = hz as f64;
    json!({
        "tape": d.tape.is_some(), "playing": d.playing, "recording": d.recording, "seconds": d.at as f64 / hz,
        "length": d.tape.as_ref().map_or(0.0, |t| t.length as f64 / hz), "recorded": d.recorded_time() as f64 / hz,
        "block": d.tape.as_ref().map(|t| t.blocks.iter().rposition(|b| b.at <= d.at)),
    })
}
pub fn tape(t: &crate::tape::Tape, hz: u64) -> Value {
    let hz = hz as f64;
    json!({
        "seconds": t.length as f64 / hz,
        "blocks": t.blocks.iter().map(|b| json!({"name": b.name, "seconds": b.at as f64 / hz, "bytes": b.data.len()})).collect::<Vec<_>>(),
        "files": t.files().iter().map(|f| json!({"name": f.header.name, "kind": f.header.kind_name(), "length": f.header.length, "first": f.header.first, "seconds": f.at as f64 / hz})).collect::<Vec<_>>(),
    })
}

fn drive(a: &Value) -> usize {
    match &a["drive"] {
        Value::String(s) if s.eq_ignore_ascii_case("b") => 1,
        v => v.as_u64().unwrap_or(0) as usize,
    }
}
fn set(b: &mut Breakpoint, a: &Value) {
    if let Some(s) = a["condition"].as_str() {
        b.condition = s.trim().into();
    }
    if let Some(s) = a["log"].as_str() {
        b.log = s.into();
    }
    if let Some(n) = a["ignore"].as_u64() {
        b.ignore = n as u32;
    }
    if let Some(v) = a["enabled"].as_bool() {
        b.enabled = v;
    }
    if let Some(v) = a["hits"].as_u64() {
        b.hits = v as u32;
    }
}
fn reason(r: &Reason) -> Value {
    json!({"kind": r.kind, "text": r.text, "breakpoint": r.breakpoint})
}
fn text<'a>(a: &'a Value, key: &str) -> Result<&'a str, String> {
    a[key].as_str().ok_or_else(|| format!("It needs “{key}”."))
}
fn flag(a: &Value, key: &str) -> bool {
    a[key].as_bool().unwrap_or(false)
}
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect()
}
pub fn unhex(s: &str) -> Option<Vec<u8>> {
    let d: Vec<u8> = s.chars().filter(|c| !c.is_whitespace()).map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
    (d.len() % 2 == 0).then(|| d.chunks(2).map(|p| p[0] << 4 | p[1]).collect())
}
