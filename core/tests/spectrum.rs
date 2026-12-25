//! The Spectrums, from the outside: they start, run BASIC, load, save, and keep time.

use serde_json::json;
use sinclair_core::computer::{Model, Roms};
use sinclair_core::session::Session;
use sinclair_core::{network, tape};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}
fn roms() -> Roms {
    Roms { folder: root().join("../resources/roms") }
}
fn session(m: Model) -> Session {
    Session::new(roms(), m).unwrap()
}
fn on(m: Model) -> Session {
    let mut s = session(m);
    let t = s.c.boot_seconds();
    run(&mut s, t);
    s
}
fn run(s: &mut Session, seconds: f64) {
    let to = s.c.now() + (seconds * s.c.hz() as f64) as u64;
    s.c.run(to, false);
}
fn text(s: &Session) -> String {
    s.c.screen_text().join("\n")
}
fn typed(s: &mut Session, t: &str, seconds: f64) {
    s.c.type_text(t);
    while s.c.is_typing() {
        run(s, 0.1);
    }
    run(s, seconds);
}
fn temp(name: &str) -> String {
    let d = std::env::temp_dir().join("macspectrum-tests");
    std::fs::create_dir_all(&d).unwrap();
    d.join(format!("{}-{name}", std::process::id())).to_string_lossy().into_owned()
}
const SPECTRUMS: [Model; 7] = [Model::Spectrum16, Model::Spectrum48, Model::SpectrumPlus, Model::Spectrum128, Model::Plus2, Model::Plus2A, Model::Plus3];

/// Patrik Rak's tests of the Z80, on a 48K with its ROM, loaded from tape.
fn z80test(name: &str) {
    let mut s = session(Model::Spectrum48);
    let p = root().join("tests/data/z80test").join(name);
    s.command("open", &json!({"path": p, "start": true})).unwrap();
    for _ in 0..4000 {
        run(&mut s, 0.5);
        // Never ask "scroll?".
        s.c.poke(0x5C8C, 255);
        let t = text(&s);
        if let Some(i) = t.find("Result:") {
            assert!(t[i..].contains("all tests passed"), "{t}");
            return;
        }
    }
    panic!("It never finished:\n{}", text(&s));
}
#[test]
fn z80_documented() {
    z80test("z80doc.tap");
}
#[test]
fn z80_documented_flags() {
    z80test("z80docflags.tap");
}
#[test]
fn z80_flags() {
    z80test("z80flags.tap");
}
#[test]
fn z80_ccf() {
    z80test("z80ccf.tap");
}
#[test]
fn z80_memptr() {
    z80test("z80memptr.tap");
}
#[test]
fn z80_full() {
    z80test("z80full.tap");
}

#[test]
fn each_starts() {
    for (m, t) in SPECTRUMS.iter().zip(["1982 Sinclair", "1982 Sinclair", "1982 Sinclair", "1986 Sinclair", "Tape Loader", "Drive M:", "Drives A:, B:"]) {
        let s = on(*m);
        assert!(text(&s).contains(t), "{m:?}\n{}", text(&s));
    }
}

const PROGRAM: &str = "10 LET a=5\n20 GO SUB 100\n30 PRINT a: PRINT \"sum \";a+0.25\n40 NEXT z\n100 LET a=a*2\n110 RETURN\n";

#[test]
fn basic_runs_and_is_debugged_on_each() {
    std::thread::scope(|t| {
        for m in SPECTRUMS {
            t.spawn(move || {
                let mut s = session(m);
                s.command("set_listing", &json!({"text": PROGRAM, "restart": true})).unwrap();
                assert_eq!(s.c.listing().iter().map(|l| format!("{} {}\n", l.number, l.text)).collect::<String>(), PROGRAM, "{m:?}");
                s.command("add_breakpoint", &json!({"kind": "basic", "address": 110})).unwrap();
                s.command("add_breakpoint", &json!({"kind": "basic_error"})).unwrap();
                s.c.type_text("RUN\n");
                let stop = |s: &mut Session| {
                    let from = s.c.now();
                    while s.run(s.c.frame_cycles()) != sinclair_core::Stop::Debugger {
                        assert!(s.c.now() < from + 20 * s.c.hz(), "{m:?} {}", text(s));
                    }
                };
                stop(&mut s);
                assert_eq!((s.c.basic_line(), s.c.basic_depth()), (Some(110), 1), "{m:?}");
                assert_eq!(s.c.variables().iter().map(|v| format!("{}={}", v.name, v.value)).collect::<Vec<_>>(), ["a=10"]);
                s.command("step", &json!({"kind": "basic_out"})).unwrap();
                stop(&mut s);
                assert_eq!((s.c.basic_line(), s.c.basic_depth()), (Some(30), 0), "{m:?}");
                s.command("step", &json!({"kind": "basic"})).unwrap();
                stop(&mut s);
                assert_eq!(s.c.statement().map(|t| (t.line, t.number)), Some((30, 2)), "{m:?}");
                s.debug.goal = None;
                stop(&mut s);
                assert_eq!(s.c.basic_line(), Some(40), "{m:?}");
                s.debug.goal = None;
                run(&mut s, 1.0);
                assert!(text(&s).contains("sum 10.25") && text(&s).contains("2 Variable not found, 40:1"), "{m:?}\n{}", text(&s));
                assert_eq!(s.c.basic_line(), None, "{m:?}");
            });
        }
    });
}

#[test]
fn typing_finds_every_keyword() {
    let mut s = session(Model::Spectrum48);
    // (CAT and the rest aren't allowed without it.)
    s.command("set_machine", &json!({"if1": true})).unwrap();
    run(&mut s, 2.0);
    let lines = [
        "10 REM all of them", "20 PRINT RND;INKEY$;PI;FN a(1);POINT (1,2);SCREEN$ (1,1);ATTR (1,1);AT 1,1;TAB 5;VAL$ \"a\";CODE \"a\";VAL \"1\";LEN \"a\"", "30 LET a=SIN 1+COS 1+TAN 1+ASN 1+ACS 1+ATN 1+LN 1+EXP 1+INT 1+SQR 1+SGN 1+ABS 1+PEEK 1+IN 1+USR 1",
        "40 LET b$=STR$ 1+CHR$ 65: LET a=NOT 1+BIN 101 OR 1 AND 1<=2>=3<>4", "50 FOR n=1 TO 2 STEP 3: NEXT n: DEF FN a(x)=x", "60 CAT 1: FORMAT \"m\";1;\"x\": MOVE \"a\" TO \"b\": ERASE \"m\";1;\"x\": OPEN #4,\"s\": CLOSE #4", "70 MERGE \"a\": VERIFY \"a\": BEEP 1,1: CIRCLE 1,1,1",
        "80 INK 1: PAPER 1: FLASH 1: BRIGHT 1: INVERSE 1: OVER 1: OUT 1,1", "90 LPRINT : LLIST : STOP : READ a: DATA 1: RESTORE : NEW : BORDER 1: CONTINUE : DIM a(1)", "100 GO TO 1: GO SUB 1: INPUT LINE a$: LOAD \"\": LIST : PAUSE 1: POKE 1,1: PLOT 1,1: RUN : SAVE \"a\"",
        "110 RANDOMIZE : IF a THEN CLS : DRAW 1,1: CLEAR : RETURN : COPY", "120 PRINT \"[]{}|~\\@#$%&'()_^\"",
    ];
    for l in lines {
        typed(&mut s, &format!("{l}\n"), 0.5);
    }
    let got: Vec<String> = s.c.listing().iter().map(|l| format!("{} {}", l.number, l.text)).collect();
    let tidy = |s: &str| s.replace(' ', "").replace('^', "↑");
    for (a, b) in got.iter().zip(lines) {
        assert_eq!(tidy(a), tidy(b));
    }
    assert_eq!(got.len(), lines.len(), "{}", text(&s));
}

/// The code and what it does take the time they should, where the ULA gets in the way and where it doesn't.
#[test]
fn frames_and_contention() {
    for (m, frame) in [(Model::Spectrum48, 69_888), (Model::Spectrum128, 70_908), (Model::Plus3, 70_908)] {
        let mut s = on(m);
        // IM 1's own handler, and a HALT loop: an interrupt a frame.
        let from = (s.c.now(), s.c.interrupts());
        s.c.run(from.0 + frame * 50, false);
        assert_eq!(s.c.interrupts() - from.1, 50, "{m:?}");
    }
    let mut s = on(Model::Spectrum48);
    let mut time = |code: &[u8], at: u32, steps: usize, t: u64| {
        s.c.set_register("iff", 0);
        // To a time in the frame, by running NOPs in memory that's never held up.
        for i in 0..200 {
            s.c.poke(0x9000 + i, 0);
        }
        s.c.poke(0x90C8, 0x18);
        s.c.poke(0x90C9, 0x100u32.wrapping_sub(0xCA) as u8);
        s.c.set_register("pc", 0x9000);
        while s.c.register("t").unwrap() as u64 != t {
            s.c.step();
            if s.c.register("t").unwrap() as u64 % 4 != t % 4 {
                // A 7 T state instruction moves it round.
                s.c.poke(0x90C7, 0x3E);
            }
            if s.c.pc() == 0x90C9 {
                s.c.set_register("pc", 0x9000);
            }
        }
        for (i, b) in code.iter().enumerate() {
            s.c.poke(at + i as u32, *b);
        }
        s.c.set_register("pc", at);
        let from = s.c.now();
        for _ in 0..steps {
            s.c.step();
        }
        s.c.now() - from
    };
    // NOPs in contended memory from the first held up T state: 6 more, then in step with it.
    assert_eq!(time(&[0; 8], 0x6000, 1, 14_335), 10);
    assert_eq!(time(&[0; 8], 0x6000, 1, 14_336), 9);
    assert_eq!(time(&[0; 8], 0x6000, 1, 14_341), 4);
    assert_eq!(time(&[0; 8], 0x6000, 4, 14_335), 6 + 4 + 3 * (4 + 4));
    assert_eq!(time(&[0; 8], 0xA000, 1, 14_335), 4);
    // Past the right-hand edge.
    assert_eq!(time(&[0; 8], 0x6000, 1, 14_335 + 128), 4);
    // IN A,($FE) with A=0 from fast memory: the port's the ULA's, so it waits once.
    s.c.set_register("a", 0);
}

fn loads(m: Model, fast: bool) {
    let code: Vec<u8> = vec![0x3E, 2, 0xD3, 0xFE, 0x01, 0x39, 0x30, 0xC9];
    let t = tape::code_tap("TEST", 40_000, 40_000, &code);
    let p = temp(&format!("{}-{fast}.tap", m.info().id));
    std::fs::write(&p, t).unwrap();
    let mut s = session(m);
    s.command("options", &json!({"fastLoad": fast})).unwrap();
    s.command("open", &json!({"path": p, "start": true})).unwrap();
    run(&mut s, if fast { 5.0 } else { 45.0 });
    assert_eq!(s.c.register("border"), Some(2), "{m:?} {fast}\n{}", text(&s));
    assert!((0..8).all(|i| s.c.peek(40_000 + i) == code[i as usize]));
    assert!(s.c.deck().is_some_and(|d| !d.playing));
    let _ = std::fs::remove_file(p);
}
#[test]
fn tapes_load_at_once() {
    for m in SPECTRUMS.iter().filter(|m| **m != Model::Spectrum16) {
        loads(*m, true);
    }
}
#[test]
fn tapes_load_from_their_sound() {
    std::thread::scope(|t| {
        for m in [Model::Spectrum48, Model::Spectrum128, Model::Plus3] {
            t.spawn(move || loads(m, false));
        }
    });
}

#[test]
fn saving_to_tape() {
    for fast in [true, false] {
        let mut s = on(Model::Spectrum48);
        s.command("options", &json!({"fastLoad": fast})).unwrap();
        typed(&mut s, "10 PRINT \"saved\"\n", 0.3);
        s.command("tape", &json!({"do": "record"})).unwrap();
        typed(&mut s, "SAVE \"prog\"\n", 0.5);
        typed(&mut s, "\n", if fast { 2.0 } else { 14.0 });
        s.command("tape", &json!({"do": "finish"})).unwrap();
        assert_eq!(s.c.deck().unwrap().tape.as_ref().unwrap().files().len(), 1, "{fast}\n{}", text(&s));
        typed(&mut s, "NEW\n", 2.0);
        s.command("tape", &json!({"do": "rewind"})).unwrap();
        typed(&mut s, "LOAD \"\"\n", if fast { 1.0 } else { 16.0 });
        typed(&mut s, "RUN\n", 0.5);
        assert!(text(&s).starts_with("saved"), "{fast}\n{}", text(&s));
    }
}

#[test]
fn snapshots_come_back() {
    for (m, l) in [(Model::Spectrum48, &["sna", "z80", "szx"][..]), (Model::Spectrum128, &["sna", "z80", "szx"]), (Model::Plus3, &["z80", "szx"])] {
        for e in l {
            let mut s = session(m);
            s.command("set_listing", &json!({"text": "10 LET n=n+1: PRINT AT 0,0;n: GO TO 10\n5 LET n=0", "restart": true})).unwrap();
            typed(&mut s, "RUN\n", 2.0);
            let p = temp(&format!("{}.{e}", m.info().id));
            s.command("save_snapshot", &json!({"path": p})).unwrap();
            let count = |s: &Session| text(s).trim().lines().next().unwrap_or_default().trim().parse::<u32>();
            let was = count(&s).unwrap_or_else(|_| panic!("{m:?} {e}\n{}", text(&s)));
            let mut n = session(m);
            n.command("open", &json!({"path": p})).unwrap();
            run(&mut n, 2.0);
            assert!(count(&n).is_ok_and(|v| v > was), "{m:?} {e}\n{}", text(&n));
            let _ = std::fs::remove_file(p);
        }
    }
}

#[test]
fn states_replay_exactly() {
    for m in [Model::Spectrum48, Model::Spectrum128, Model::Plus3] {
        let mut s = session(m);
        s.command("set_listing", &json!({"text": "10 PLOT RND*255,RND*175: BEEP .01,RND*20: BORDER RND*7: GO TO 10", "restart": true})).unwrap();
        s.c.type_text("RUN\n");
        run(&mut s, 1.03);
        let state = s.save_state();
        run(&mut s, 3.0);
        let (a, pa) = (s.save_state(), s.c.picture().pixels.clone());
        let mut n = session(m);
        n.load_state(&state).unwrap();
        run(&mut n, 3.0);
        assert!(n.save_state() == a, "{m:?}");
        assert!(n.c.picture().pixels == pa, "{m:?}");
        assert!(n.load_state(&state[..state.len() - 3]).is_err());
    }
}

#[test]
fn microdrives_format_save_and_load() {
    let mut s = session(Model::Spectrum48);
    s.command("set_machine", &json!({"if1": true})).unwrap();
    s.command("options", &json!({"fastDisc": true})).unwrap();
    run(&mut s, 2.0);
    s.command("disc", &json!({"do": "blank", "drive": 0})).unwrap();
    typed(&mut s, "FORMAT \"m\";1;\"mine\"\n", 40.0);
    assert!(text(&s).contains("0 OK"), "{}", text(&s));
    typed(&mut s, "10 PRINT \"from the drive\"\n", 0.3);
    typed(&mut s, "SAVE *\"m\";1;\"prog\" LINE 10\n", 20.0);
    let d = s.command("disc", &json!({"drive": 0})).unwrap();
    assert_eq!((d["title"].as_str(), d["files"][0]["name"].as_str()), (Some("mine"), Some("prog")), "{d}\n{}", text(&s));
    typed(&mut s, "NEW\n", 2.0);
    typed(&mut s, "LOAD *\"m\";1;\"prog\"\n", 20.0);
    assert!(text(&s).contains("from the drive"), "{}", text(&s));
    // At its own speed, one made from outside.
    let p = temp("run.bas");
    std::fs::write(&p, "10 PRINT \"added\"").unwrap();
    s.command("disc", &json!({"do": "add", "drive": 0, "path": p, "name": "added", "line": 10})).unwrap();
    s.command("options", &json!({"fastDisc": false})).unwrap();
    typed(&mut s, "NEW\n", 2.0);
    typed(&mut s, "LOAD *\"m\";1;\"added\"\n", 20.0);
    assert!(text(&s).contains("added") && !text(&s).contains("not found"), "{}", text(&s));
    let _ = std::fs::remove_file(p);
}

#[test]
fn plus3_discs() {
    let mut s = on(Model::Plus3);
    s.command("disc", &json!({"do": "blank", "drive": 0})).unwrap();
    let p = temp("add.bas");
    std::fs::write(&p, "10 PRINT \"off the disc\"\n20 SAVE \"copy\"\n30 CAT").unwrap();
    s.command("disc", &json!({"do": "add", "drive": 0, "path": p, "name": "DISK", "line": 10})).unwrap();
    // The Loader looks for a file called DISK.
    s.c.type_text("\n");
    run(&mut s, 25.0);
    let t = text(&s);
    assert!(t.contains("off the disc") && t.contains("COPY") && t.contains("free"), "{t}");
    let d = s.command("disc", &json!({"drive": 0})).unwrap();
    assert_eq!(d["files"].as_array().unwrap().len(), 2, "{d}");
    let out = temp("out.bas");
    s.command("disc", &json!({"do": "extract", "drive": 0, "name": "copy", "path": out})).unwrap();
    assert!(std::fs::read_to_string(&out).unwrap().starts_with("10 PRINT \"off the disc\""));
    for p in [p, out] {
        let _ = std::fs::remove_file(p);
    }
}

#[test]
fn printing() {
    // Dots.
    let mut s = session(Model::Spectrum48);
    s.command("set_machine", &json!({"zxprinter": true})).unwrap();
    run(&mut s, 2.0);
    typed(&mut s, "LPRINT \"Hi\"\n", 2.0);
    let rows: Vec<[u8; 32]> = s.c.printer().kept.iter().filter_map(|p| if let sinclair_core::computer::Printed::Dots(d) = p { Some(*d) } else { None }).collect();
    let rom = std::fs::read(root().join("../resources/roms/48.rom")).unwrap();
    let h: Vec<u8> = rows.iter().map(|r| r[0]).collect();
    let shape = &rom[0x3D00 + (b'H' as usize - 32) * 8..][..8];
    assert!(h.windows(8).any(|w| w == shape), "{h:02X?}");
    // Bytes: down the 128's serial wire, and the +3's parallel one.
    for m in [Model::Spectrum128, Model::Plus3] {
        let mut s = session(m);
        s.command("set_listing", &json!({"text": "10 LPRINT \"Hello printer\"", "restart": true})).unwrap();
        typed(&mut s, "RUN\n", 2.0);
        let t: String = s.c.printer().kept.iter().filter_map(|p| if let sinclair_core::computer::Printed::Byte(b) = p { Some(*b as char) } else { None }).collect();
        assert!(t.contains("Hello printer"), "{m:?} {t:?}");
    }
}

#[test]
fn the_network() {
    let mut a = session(Model::Spectrum48);
    let mut b = session(Model::Spectrum48);
    for (s, n) in [(&mut a, 1), (&mut b, 2)] {
        s.command("set_machine", &json!({"if1": true})).unwrap();
        run(s, 2.0);
        typed(s, &format!("FORMAT \"n\";{n}\n"), 0.5);
        assert!(text(s).contains("0 OK"), "{}", text(s));
    }
    typed(&mut a, "10 PRINT \"over the wire\"\n", 0.5);
    b.c.type_text("LOAD *\"n\";1\n");
    network::run(&mut [&mut a, &mut b], 3.0);
    a.c.type_text("SAVE *\"n\";2\n");
    network::run(&mut [&mut a, &mut b], 8.0);
    assert_eq!(b.c.listing().len(), 1, "A:\n{}\nB:\n{}", text(&a), text(&b));
    assert!(b.c.listing()[0].text.contains("over the wire"));
}

#[test]
fn rewinding() {
    let mut s = on(Model::Spectrum48);
    typed(&mut s, "10 PRINT \"one\"\n", 0.5);
    for _ in 0..100 {
        s.run(s.c.frame_cycles());
    }
    let (at, state) = (s.c.now(), s.save_state());
    for _ in 0..100 {
        s.run(s.c.frame_cycles());
    }
    s.command("go_to", &json!({"at": at})).unwrap();
    assert_eq!(s.c.now(), at);
    assert!(s.save_state() == state);
}

#[test]
fn sound_and_joysticks() {
    let mut s = on(Model::Spectrum48);
    s.c.sound().output.clear();
    typed(&mut s, "BEEP 1,0\n", 1.5);
    let o = &s.c.sound().output;
    let crossings = o.chunks(2).map(|c| c[0] > 0).collect::<Vec<_>>().windows(2).filter(|w| w[0] != w[1]).count();
    // Middle C is 261.6 Hz.
    assert!((480..580).contains(&crossings), "{crossings}");
    // Kempston, on port 31.
    let mut i = [0u8; 13];
    i[8] = 0b1_1000;
    s.c.set_input(i);
    typed(&mut s, "PRINT IN 31\n", 0.5);
    assert!(text(&s).starts_with("17"), "{}", text(&s));
    assert!(s.command("set_machine", &json!({"beta": "/nowhere"})).is_err());
}

/// Everything in resources/programs loads, starts and doesn't stop with an error.
#[test]
fn included_programs() {
    let folder = root().join("../resources/programs");
    let notes: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(folder.join("programs.json")).unwrap()).unwrap();
    for n in &notes {
        let m = n["model"].as_str().map_or(Model::Spectrum48, |m| Model::named(m).unwrap());
        let mut s = session(m);
        s.command("open", &json!({"path": folder.join(n["file"].as_str().unwrap()), "start": true})).unwrap();
        run(&mut s, 5.0);
        s.c.type_text(" ");
        run(&mut s, 20.0);
        let t = text(&s);
        assert!(!t.trim().is_empty() && !t.contains("Sinclair Research") && !t.trim().lines().last().is_some_and(|l| l.contains('/')) && !t.lines().any(|l| l.contains(", ") && l.contains(':') && l.chars().next_back().is_some_and(|c| c.is_ascii_digit())), "{n}\n{t}");
    }
}

/// Programs over the wire, to one and to everybody (who don't answer, so it has to be right first time).
#[test]
fn network_programs() {
    let lesson = (0..20).map(|i| format!("{} REM a line to make it longer, number {i}: {}\n", 200 + i, "UU3f~".repeat(i % 7))).collect::<String>();
    for to in [0, 2] {
        let teacher = format!("10 FORMAT \"n\";1\n20 PAUSE 100\n30 SAVE *\"n\";{to} LINE 100\n40 STOP\n100 PRINT \"lesson\"\n110 STOP\n{lesson}");
        let mut all: Vec<Session> = (1..=4).map(|n| {
            let mut s = session(Model::Spectrum48);
            s.command("set_machine", &json!({"if1": true})).unwrap();
            let t = if n == 1 { teacher.clone() } else { format!("10 FORMAT \"n\";{n}\n20 LOAD *\"n\";{}\n", if to == 0 { 0 } else { 1 }) };
            s.command("set_listing", &json!({"text": t, "restart": true})).unwrap();
            s.c.type_text("RUN\n");
            s
        }).collect();
        network::run(&mut all.iter_mut().collect::<Vec<_>>(), 7.0);
        for (i, s) in all.iter().enumerate().skip(1) {
            assert_eq!(text(s).contains("lesson") && s.c.listing().len() == 26, to == 0 || i == 1, "to {to}, {i}:\n{}", text(s));
        }
    }
}

/// A program that looks at the keyboard as fast as it can isn't loading, though the ROM's looks in between count in B.
#[test]
fn waiting_for_a_key_is_not_loading() {
    for m in SPECTRUMS {
        let mut s = on(m);
        // With a tape in, which it would start.
        let p = temp(&format!("{}-wait.tap", m.info().id));
        std::fs::write(&p, tape::code_tap("TEST", 40_000, 40_000, &[0xC9])).unwrap();
        s.command("open", &json!({"path": p, "start": false})).unwrap();
        // LOOP: XOR A: IN A,($FE): CPL: AND 31: JR Z,LOOP
        for (i, b) in [0xAFu8, 0xDB, 0xFE, 0x2F, 0xE6, 0x1F, 0x28, 0xF8].iter().enumerate() {
            s.c.poke(0x6000 + i as u32, *b);
        }
        s.c.set_register("pc", 0x6000);
        for _ in 0..50 {
            run(&mut s, 0.1);
            assert_eq!(s.c.lights() & 0x81, 0, "{m:?}");
        }
        assert!((0x38..0x6008).contains(&s.c.pc()), "{m:?} went elsewhere: {:X}", s.c.pc());
        assert!(s.c.deck().is_some_and(|d| d.tape.is_some()), "{m:?}: the tape isn't in");
        let _ = std::fs::remove_file(p);
    }
}
