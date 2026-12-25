//! macspectrum-cli: a Sinclair without a window.

use sinclair_core::computer::{Family, Model, Roms, INPUT};
use sinclair_core::session::{boot, lone_command, Session};
use sinclair_core::{keys, png, Stop};
use serde_json::{json, Value};
use std::process::exit;

const HELP: &str = "\
macspectrum-cli: Sinclair computers without a window.

  macspectrum-cli run [FILE] [options]    Run a tape, disc, cartridge, snapshot, BASIC (bas) or Z80 source (asm), or a ZIP of one
      --model ID            zx80, zx81, ts1000, 16k, 48k, plus, 128k, plus2, plus2a, plus3 or ql (48k, or whatever the file needs)
      --fit JSON            What's plugged in, such as '{\"if1\": true}': `options` lists them
      --seconds N           Emulated seconds to run (10)
      --type TEXT           Type this when it’s ready (\\n for ENTER)
      --press AT:KEY[+KEY][:FOR]   Hold keys at a time, for so many seconds (0.1). Repeatable
      --screenshot FILE     Write the last frame, as a PNG
      --text                Print what’s on the screen at the end
      --wav FILE            Write the sound
      --state FILE          Write a save state at the end
      --from FILE           Start from a save state
      --log ADDRESS=TEXT    A log point: prints TEXT, with its {expressions}, each time ADDRESS runs
      --do COMMAND[=JSON]   At the end, do one of the core’s commands and print its answer. Repeatable
  macspectrum-cli models                  The models there are
  macspectrum-cli options MODEL           What can be plugged into one
  macspectrum-cli info FILE               What’s in a file
  macspectrum-cli assemble FILE.asm OUT.tap     Assemble to a tape that loads and starts itself
  macspectrum-cli bench [FILE] [SECONDS] [MODEL]   How fast it runs";

fn fail<T>(e: impl std::fmt::Display) -> T {
    eprintln!("macspectrum-cli: {e}");
    exit(1)
}

/// The ROMs: MACSPECTRUM_ROMS, beside this program in the app, or in the source tree.
fn roms() -> Roms {
    if let Ok(p) = std::env::var("MACSPECTRUM_ROMS") {
        return Roms { folder: p.into() };
    }
    let exe = std::env::current_exe().and_then(|e| e.canonicalize()).unwrap_or_default();
    for up in exe.ancestors().skip(1) {
        for p in ["Resources/roms", "resources/roms"] {
            if up.join(p).join("48.rom").exists() {
                return Roms { folder: up.join(p) };
            }
        }
    }
    fail("The ROMs can’t be found: say where with MACSPECTRUM_ROMS.")
}
fn model(id: &str) -> Model {
    Model::named(id).unwrap_or_else(|| fail(format!("“{id}” isn’t a model.")))
}
fn machine(id: &str) -> Session {
    Session::new(roms(), model(id)).unwrap_or_else(fail)
}
fn command(s: &mut Session, name: &str, a: Value) -> Value {
    s.command(name, &a).unwrap_or_else(fail)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| a.get(i).map(|s| s.as_str()).unwrap_or_else(|| { println!("{HELP}"); exit(2) });
    let print = |v: Result<Value, String>| println!("{}", serde_json::to_string_pretty(&v.unwrap_or_else(fail)).unwrap());
    match arg(0) {
        "run" => run(&a[1..], None, None),
        "bench" => run(&a[1..2.min(a.len())], Some(a.get(2).and_then(|s| s.parse().ok()).unwrap_or(60.0)), a.get(3).map(|s| s.as_str())),
        "info" => print(lone_command("look", &json!({"path": arg(1)}))),
        "models" => print(lone_command("models", &json!({}))),
        "options" => print(machine(arg(1)).command("options_fitted", &json!({}))),
        "assemble" => {
            let s = machine("48k");
            let v = sinclair_core::debug::View { c: &*s.c, symbols: &s.symbols };
            let p = sinclair_core::asm::assemble_file(std::path::Path::new(arg(1)), &v).unwrap_or_else(fail);
            let code: Vec<_> = p.lines.iter().filter(|l| !l.bytes.is_empty()).collect();
            let from = code.iter().map(|l| l.address).min().unwrap_or_else(|| fail("There’s no code in it."));
            let end = code.iter().map(|l| l.address as usize + l.bytes.len()).max().unwrap();
            let mut b = vec![0u8; end - from as usize];
            for l in code {
                b[(l.address - from) as usize..][..l.bytes.len()].copy_from_slice(&l.bytes);
            }
            let entry = p.entry.unwrap_or(from);
            std::fs::write(arg(2), sinclair_core::tape::code_tap("CODE", from, entry, &b)).unwrap_or_else(fail);
            println!("{} bytes at ${from:04X}, starting at ${entry:04X}", b.len());
        }
        "help" | "--help" | "-h" => println!("{HELP}"),
        c => fail(format!("There’s no “{c}” command. Try “macspectrum-cli help”.")),
    }
}

fn run(a: &[String], bench: Option<f64>, on: Option<&str>) {
    let mut id = on.map(String::from);
    let mut after = vec![];
    let (mut file, mut seconds) = (None, bench.unwrap_or(10.0));
    let (mut shot, mut wav, mut state, mut from, mut typed) = (None, None, None, None, None);
    let (mut presses, mut logs, mut text, mut hardware) = (Vec::new(), Vec::new(), false, json!({}));
    let mut it = a.iter();
    while let Some(x) = it.next() {
        let mut next = || it.next().cloned().unwrap_or_else(|| fail(format!("{x} needs something after it.")));
        match x.as_str() {
            "--seconds" => seconds = next().parse().unwrap_or_else(fail),
            "--screenshot" => shot = Some(next()),
            "--wav" => wav = Some(next()),
            "--state" => state = Some(next()),
            "--from" => from = Some(next()),
            "--type" => typed = Some(next().replace("\\n", "\n")),
            "--log" => logs.push(next()),
            "--text" => text = true,
            "--model" => id = Some(next()),
            "--fit" => hardware = serde_json::from_str(&next()).unwrap_or_else(fail),
            "--do" => after.push(next()),
            "--press" => {
                let p = next();
                let w: Vec<&str> = p.split(':').collect();
                let at: f64 = w[0].parse().unwrap_or_else(fail);
                let keys = w.get(1).copied().unwrap_or("").split('+').map(String::from).collect::<Vec<_>>();
                presses.push((at, at + w.get(2).map_or(0.1, |s| s.parse().unwrap_or_else(fail)), keys));
            }
            o if o.starts_with("--") => fail(format!("There’s no {o} option.")),
            f => file = Some(f.to_string()),
        }
    }
    let mut s = machine(id.as_deref().unwrap_or("48k"));
    s.rewind.enabled = false;
    command(&mut s, "set_machine", hardware);
    match (&file, from) {
        (_, Some(f)) => s.load_state(&std::fs::read(f).unwrap_or_else(fail)).unwrap_or_else(fail),
        (Some(f), _) => {
            let mut o = json!({"path": f});
            if let Some(m) = &id {
                o["model"] = json!(m);
            }
            command(&mut s, "open", o);
        }
        _ => {
            boot(&mut *s.c);
        }
    }
    if let Some(t) = typed {
        command(&mut s, "type", json!({"text": t}));
    }
    for l in logs {
        let (at, text) = l.split_once('=').unwrap_or_else(|| fail("A log point is ADDRESS=TEXT."));
        command(&mut s, "add_breakpoint", json!({"address": at, "log": text}));
    }
    let begin = s.seconds();
    let start = std::time::Instant::now();
    let (mut sound, mut logged) = (Vec::new(), 0);
    while s.seconds() < begin + seconds {
        let t = s.seconds() - begin;
        let mut rows = [0u8; INPUT];
        let f: Family = s.c.model().info().family;
        for k in presses.iter().filter(|p| t >= p.0 && t < p.1).flat_map(|p| &p.2).flat_map(|k| keys::named(f, k).unwrap_or_else(|| fail(format!("There’s no “{k}” key.")))) {
            rows[*k as usize >> 4] |= 1 << (k & 7);
        }
        s.input(rows);
        if s.run(s.c.frame_cycles()) == Stop::Debugger {
            break;
        }
        if wav.is_some() {
            sound.append(&mut s.c.sound().output);
        } else {
            s.c.sound().output.clear();
        }
        for l in s.debug.log.iter().filter(|l| l.number > logged) {
            println!("{:10.4}  {}", l.at as f64 / s.c.hz() as f64, l.text);
        }
        logged = s.debug.log_total;
    }
    let took = start.elapsed().as_secs_f64();
    if bench.is_some() {
        println!("{seconds:.0} emulated seconds in {took:.2}: {:.1} times a real one’s speed.", seconds / took);
    }
    if let Some(p) = shot {
        std::fs::write(p, png::encode(&s.c.picture().pixels, s.c.picture().width, 1, (1.0 / s.c.picture().aspect).round().max(1.0) as usize)).unwrap_or_else(fail);
    }
    if text {
        println!("{}", command(&mut s, "screen_text", json!({}))["text"].as_str().unwrap());
    }
    if let Some(p) = wav {
        let n = sound.len() as u32 * 2;
        let mut o = b"RIFF".to_vec();
        o.extend((n + 36).to_le_bytes());
        o.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0\x44\xAC\0\0\x10\xB1\x02\0\x04\0\x10\0data");
        o.extend(n.to_le_bytes());
        o.extend(sound.iter().flat_map(|v| v.to_le_bytes()));
        std::fs::write(p, o).unwrap_or_else(fail);
    }
    if let Some(p) = state {
        std::fs::write(p, s.save_state()).unwrap_or_else(fail);
    }
    for d in after {
        let (n, j) = d.split_once('=').unwrap_or((&d, "{}"));
        let v = command(&mut s, n, serde_json::from_str(j).unwrap_or_else(fail));
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
    }
}
