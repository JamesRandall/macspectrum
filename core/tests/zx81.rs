//! The ZX80, ZX81 and TS1000, with their own ROMs: what a person would see, type, print and keep.

use serde_json::{json, Value};
use sinclair_core::computer::{build, Computer, Model, Printed, Roms, JOYSTICK};
use sinclair_core::session::Session;
use sinclair_core::Stop;

fn roms() -> Roms {
    Roms { folder: std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../resources/roms") }
}
fn on(m: Model) -> Box<dyn Computer> {
    let mut c = build(m, &roms()).unwrap();
    run(&mut *c, 3.0);
    c
}
fn run(c: &mut dyn Computer, seconds: f64) {
    let to = c.now() + (seconds * c.hz() as f64) as u64;
    c.run(to, false);
}
/// Types, and lets it be dealt with.
fn enter(c: &mut dyn Computer, t: &str) {
    c.type_text(t);
    for _ in 0..600 {
        run(c, 0.1);
        if !c.is_typing() {
            break;
        }
    }
    assert!(!c.is_typing(), "still typing {t}");
    run(c, 1.0);
}
fn screen(c: &dyn Computer) -> String {
    c.screen_text().iter().map(|l| l.trim_end()).collect::<Vec<_>>().join("\n")
}
fn shows(c: &dyn Computer, what: &str) {
    assert!(screen(c).contains(what), "no {what} on:\n{}", screen(c));
}
fn list(c: &dyn Computer) -> Vec<String> {
    c.listing().iter().map(|l| l.text.clone()).collect()
}
fn insert(c: &mut dyn Computer, name: &str, d: &[u8]) -> Value {
    c.insert(name, d, 0, true, &Value::Null).unwrap()
}
/// Runs until the loading's done.
fn loaded(c: &mut dyn Computer) -> f64 {
    let from = c.now();
    for _ in 0..4000 {
        run(c, 0.1);
        if !c.is_loading() {
            break;
        }
    }
    assert!(!c.is_loading(), "still loading:\n{}", screen(c));
    run(c, 1.0);
    (c.now() - from) as f64 / c.hz() as f64
}
/// Black dots in part of the picture.
fn ink(c: &dyn Computer, x: std::ops::Range<usize>, y: std::ops::Range<usize>) -> usize {
    let p = c.picture();
    y.flat_map(|y| x.clone().map(move |x| (x, y))).filter(|(x, y)| p.pixels[y * p.width + x] & 0xFF < 100).count()
}

#[test]
fn each_model_gets_to_its_cursor() {
    for (m, size) in [(Model::Zx80, (352, 288)), (Model::Zx81, (352, 288)), (Model::Ts1000, (352, 240))] {
        let mut c = on(m);
        c.run(u64::MAX, true);
        let p = c.picture();
        assert_eq!((p.width, p.height), size);
        // Only the cursor's on the screen, at the left of the text, and it's an inverse K.
        let all = ink(&*c, 0..size.0, 0..size.1);
        let bottom = if size.1 == 240 { 208..216 } else { 232..240 };
        assert!((35..64).contains(&all), "{m:?}: {all}");
        assert_eq!(ink(&*c, 48..56, bottom), all, "{m:?}");
        shows(&*c, "K");
    }
}

#[test]
fn frames_are_the_right_length() {
    // 310 lines, or 262, of 207 T states. (The ZX80's lines wait for interrupts, so its frame isn't a whole number.)
    for (m, t) in [(Model::Zx81, 64_170), (Model::Ts1000, 54_234), (Model::Zx80, 64_167)] {
        let mut c = on(m);
        c.run(u64::MAX, true);
        for _ in 0..5 {
            let at = c.now();
            for _ in 0..8 {
                assert_eq!(c.run(u64::MAX, true), Stop::Frame);
            }
            // (A frame's noticed at the end of an instruction.)
            assert!((c.now() - at).abs_diff(t * 8) < 24, "{m:?}: {}", (c.now() - at) as f64 / 8.0);
        }
        // Exactly, from the same place in the ROM.
        let mut at = vec![];
        let place = if m == Model::Zx80 { 0x19C } else { 0x281 };
        while at.len() < 4 {
            if c.pc() == place {
                at.push(c.now());
            }
            c.step();
        }
        assert_eq!(at[1] - at[0], t, "{m:?}");
        assert_eq!(at[3] - at[2], t, "{m:?}");
    }
}

#[test]
fn typed_programs_run() {
    let mut c = on(Model::Zx81);
    enter(&mut *c, "10 for n=1 to 3\n20 print n;\" \";sqr (n*n);tab 10;chr$ (37+n)\n30 next n\n40 IF N>=4 THEN PRINT \"OK\";PI\nrun\n");
    run(&mut *c, 5.0);
    shows(&*c, "1 1       A\n2 2       B\n3 3       C\nOK3.1415927");
    shows(&*c, "0/40");
    assert_eq!(list(&*c)[1], "20 PRINT N;\" \";SQR (N*N);TAB 10;CHR$ (37+N)");
    // FAST does the same, with nothing on the screen till it's done.
    enter(&mut *c, "FAST\nPRINT \"QUICK\",INKEY$=\"\"\n");
    shows(&*c, "QUICK           1");

    let mut c = on(Model::Zx80);
    enter(&mut *c, "10 FOR N=1 TO 3\n20 PRINT N*N,CHR$(37+N)\n30 NEXT N\n40 IF N=4 THEN PRINT \"OK\";PEEK(16424)\nRUN\n");
    shows(&*c, "1       A\n4       B\n9       C\nOK0");
    assert_eq!(list(&*c)[3], "40 IF N=4 THEN PRINT \"OK\";PEEK(16424)");
}

#[test]
fn input_and_subroutines() {
    let mut c = on(Model::Zx81);
    c.set_listing("10 INPUT A$\n20 INPUT N\n30 GOSUB 100\n40 STOP\n100 PRINT A$;N\n110 RETURN").unwrap();
    enter(&mut *c, "RUN\nstop to 1\n2+SIN 0\n");
    shows(&*c, "STOP TO 12");
    shows(&*c, "9/40");
}

#[test]
fn a_joystick_presses_the_cursor_keys() {
    let mut c = on(Model::Zx81);
    c.set_listing("10 PRINT INKEY$;\n20 GOTO 10").unwrap();
    enter(&mut *c, "RUN\n");
    let mut i = [0; 13];
    i[JOYSTICK] = 1;
    c.set_input(i);
    run(&mut *c, 0.5);
    shows(&*c, "77");
}

const LISTING_81: &str = "\
1 REM HELLO THERE, %A▘█
5 REM \\{2A 0C 40 76 C9}
10 LET A$=\"A TO \"\"B\"\"\"+STR$ 1.5E3
20 DIM B(10,2)
30 IF A$=\"\" OR NOT INKEY$<>\"X\" THEN GOTO VAL \"10\"
40 PRINT AT 1,2;A$(1 TO 3);TAB 5;-.5**2;PI
50 FOR I=10 TO 1 STEP -1
60 POKE 16514,PEEK (I+16514)
70 RAND USR 16514
80 LPRINT \"%H%I\";RND";
const LISTING_80: &str = "\
1 REM HELLO; A+B
10 LET A$=\"HI THERE\"
20 DIM B(10)
30 IF A$=\"\" OR NOT B(1)<3 THEN GO TO 10
40 PRINT A$,B(2)**2/-3;
50 FOR I=1 TO 10
60 RANDOMISE USR(16427)";

#[test]
fn listings_go_there_and_back() {
    for (m, text) in [(Model::Zx81, LISTING_81), (Model::Ts1000, "10 PRINT \"HI\""), (Model::Zx80, LISTING_80)] {
        let mut c = on(m);
        if m == Model::Zx80 {
            c.configure(&json!({"ram": 16})).unwrap();
            run(&mut *c, 3.0);
        }
        assert_eq!(c.set_listing(text).unwrap(), text.lines().count());
        assert_eq!(list(&*c).join("\n"), text);
        run(&mut *c, 2.0);
        // The ROM agrees.
        shows(&*c, if m == Model::Ts1000 { "PRINT \"HI\"" } else { "HELLO" });
        assert_eq!(list(&*c).join("\n"), text);
    }
    let mut c = on(Model::Zx81);
    assert!(c.set_listing("10 HELLO").unwrap_err().contains("HELLO"));
    assert!(c.set_listing("PRINT 1").is_err());
}

/// What's typed at the ROM is what the tokeniser makes, byte for byte.
#[test]
fn the_rom_makes_the_same_of_it() {
    let text = "10 LET A=1.5+10*255-65535/3\n20 PRINT \"A\";SIN 2;AT 0,12;A\n30 IF A<=2E3 THEN GOTO 10\n";
    let program = |c: &dyn Computer| (0x407D..0x4100).map(|a| c.peek(a)).collect::<Vec<u8>>();
    let mut a = on(Model::Zx81);
    a.set_listing(text).unwrap();
    let mut b = on(Model::Zx81);
    enter(&mut *b, text);
    let n = u16::from_le_bytes([a.peek(0x400C), a.peek(0x400D)]) as usize - 0x407D;
    assert_eq!(program(&*a)[..n], program(&*b)[..n]);
}

#[test]
fn programs_load_both_ways() {
    for (m, ext, listing) in [(Model::Zx81, "p", "10 REM TAPE\n20 PRINT \"LOADED\""), (Model::Zx80, "o", "10 REM TAPE\n20 PRINT \"LOADED\"")] {
        let mut c = on(m);
        c.set_listing(listing).unwrap();
        run(&mut *c, 1.0);
        let file = c.save_snapshot(ext).unwrap();
        assert_eq!(c.knows(&format!("T.{ext}"), &file), Some("tape"));
        for fast in [true, false] {
            let mut c = build(m, &roms()).unwrap();
            c.settings(&json!({"fastLoad": fast}));
            insert(&mut *c, &format!("T.{ext}"), &file);
            let took = loaded(&mut *c);
            assert_eq!(fast, took < 5.0, "{m:?}: {took}");
            shows(&*c, "LOADED");
            assert_eq!(list(&*c).join("\n"), listing);
            assert_eq!(c.save_snapshot(ext).unwrap().len(), file.len(), "{m:?}");
        }
    }
}

#[test]
fn programs_that_start_themselves_do() {
    let mut c = on(Model::Zx81);
    c.set_listing("10 LET A=A+1\n20 PRINT A;\" \";\n30 GOTO 10").unwrap();
    enter(&mut *c, "LET A=5\nGOTO 10\n");
    assert!(c.basic_line().is_some());
    let file = c.save_snapshot("p81").unwrap();
    let mut c = on(Model::Zx81);
    insert(&mut *c, "x.p81", &file);
    loaded(&mut *c);
    assert!(c.basic_line().is_some());
    shows(&*c, "6 7 8 ");
}

/// SAVE to a tape that's recording, and LOAD it by name from what was recorded.
#[test]
fn what_is_saved_can_be_loaded() {
    for m in [Model::Zx81, Model::Zx80] {
        let mut s = Session::new(roms(), m).unwrap();
        run(&mut *s.c, 3.0);
        s.c.set_listing("10 PRINT \"SAVED\"").unwrap();
        s.command("tape", &json!({"do": "record"})).unwrap();
        enter(&mut *s.c, if m == Model::Zx81 { "SAVE \"TEST\"\n" } else { "SAVE\n" });
        loaded(&mut *s.c);
        let p = std::env::temp_dir().join(format!("zx81-{}-{m:?}.tzx", std::process::id()));
        let v = s.command("tape", &json!({"do": "finish", "path": p.to_str().unwrap()})).unwrap();
        let tzx = std::fs::read(&p).unwrap();
        std::fs::remove_file(p).unwrap();
        assert!(v["length"].as_f64().unwrap() > 5.0);
        assert_eq!(sinclair_core::zx81::on_tape(&tzx).unwrap()[0], m);
        for fast in [true, false] {
            s.c.settings(&json!({"fastLoad": fast}));
            s.c.power_cycle();
            run(&mut *s.c, 3.0);
            s.command("tape", &json!({"do": "rewind"})).unwrap();
            enter(&mut *s.c, if m == Model::Zx81 { "LOAD \"TEST\"\n" } else { "LOAD\n" });
            loaded(&mut *s.c);
            assert_eq!(list(&*s.c), ["10 PRINT \"SAVED\""], "{m:?} {fast}");
        }
    }
}

/// A recording as a WAV, either way up. (The ROM itself only listens to one of them.)
#[test]
fn a_wav_loads() {
    for (up, fast) in [(true, true), (true, false), (false, true)] {
        load_wav(up, fast);
    }
}
fn load_wav(up: bool, fast: bool) {
    let mut c = on(Model::Zx81);
    c.set_listing("10 PRINT \"WAV\"").unwrap();
    let file = c.save_snapshot("p").unwrap();
    // One's made from the bytes, at 22050 Hz.
    let mut sound = vec![0x80u8; 22050];
    let mut at = 0.0;
    let mut level = |v: &mut Vec<u8>, high: bool, us: f64| {
        at += us * 0.02205;
        while at >= 1.0 {
            at -= 1.0;
            v.push(if high != up { 0x20 } else { 0xE0 });
        }
    };
    for b in [0x26 | 0x80].iter().chain(&file) {
        for k in 0..8 {
            for _ in 0..if b << k & 0x80 != 0 { 9 } else { 4 } {
                level(&mut sound, true, 150.0);
                level(&mut sound, false, 150.0);
            }
            level(&mut sound, false, 1300.0);
        }
    }
    sound.extend([0x80; 22050]);
    let n = sound.len() as u32;
    let mut wav = [&b"RIFF"[..], &(n + 36).to_le_bytes(), b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x22\x56\0\0\x22\x56\0\0\x01\0\x08\0data", &n.to_le_bytes()].concat();
    wav.extend(sound);
    let mut c = on(Model::Zx81);
    c.settings(&json!({"fastLoad": fast}));
    insert(&mut *c, "x.wav", &wav);
    loaded(&mut *c);
    shows(&*c, "WAV");
}

#[test]
fn the_printer_prints() {
    let mut c = on(Model::Zx81);
    enter(&mut *c, "LPRINT \"HI\"\n");
    run(&mut *c, 2.0);
    let rows: Vec<[u8; 32]> = c.printer().kept.iter().map(|p| if let Printed::Dots(d) = p { *d } else { panic!() }).collect();
    // The ROM's own H and I.
    let letter = |c: u32| (0..8).map(move |r| 0x1E00 + c * 8 + r);
    let want: Vec<[u8; 2]> = letter(0x2D).zip(letter(0x2E)).map(|(h, i)| [c.peek(h), c.peek(i)]).collect();
    assert_eq!(rows.iter().map(|r| [r[0], r[1]]).collect::<Vec<_>>(), want);
    assert!(rows.iter().all(|r| r[2..] == [0; 30]));
    enter(&mut *c, "PRINT \"X\"\nCOPY\n");
    run(&mut *c, 15.0);
    assert_eq!(c.printer().total, 8 + 22 * 8);
}

fn assemble(s: &mut Session, source: &str) {
    let p = std::env::temp_dir().join(format!("zx81-{}-{:?}.asm", std::process::id(), std::thread::current().id()));
    std::fs::write(&p, source).unwrap();
    s.command("open", &json!({"path": p.to_str().unwrap(), "model": "zx81"})).unwrap();
    std::fs::remove_file(p).unwrap();
}

/// A picture made by a program's own display routine, with patterns from RAM.
#[test]
fn high_resolution_comes_from_ram() {
    let mut s = Session::new(roms(), Model::Zx81).unwrap();
    assemble(&mut s, "
        org $4600
start:  out ($fd),a
        ld hl,$6000
        ld b,192
fill:   ld a,b          ; a diagonal in each eight lines
        and 7
        ld e,1
        jr z,put
turn:   sla e
        dec a
        jr nz,turn
put:    ld c,32
each:   ld (hl),e
        inc hl
        dec c
        jr nz,each
        djnz fill
        ld hl,$5f00     ; 31 NOPs and a RET that's the length of a RET that isn't
        ld b,31
clear:  ld (hl),0
        inc hl
        djnz clear
        ld (hl),$d0
frame:  ld a,$7f
        in a,($fe)
        ld b,95
wait:   djnz wait
        out ($ff),a
        ld de,440
top:    dec de
        ld a,d
        or e
        jr nz,top
        call sync
        ld b,12
side:   djnz side
        ld hl,$6000
        ld de,32
        ld b,192
line:   ld a,h
        ld i,a
        ld a,l
        ld r,a
        call $df00
        add hl,de
        nop
        dec b
        jp nz,line
        jr frame
sync:   ld bc,$0101     ; the ROM's interrupt routine returns from this one
        ld a,$f0
        ld r,a
        ei
        halt");
    run(&mut *s.c, 6.0);
    s.c.run(u64::MAX, true);
    // Each line has one dot in eight, one to the side of the last's.
    let p = s.c.picture();
    let dots = |y: usize| (72..272).filter(|x| p.pixels[y * p.width + x] & 0xFF < 100).collect::<Vec<_>>();
    for y in 80..200 {
        let (a, b) = (dots(y), dots(y + 1));
        assert_eq!(a.len(), 25, "line {y}");
        assert!(a.windows(2).all(|w| w[1] - w[0] == 8));
        assert_eq!((b[0] + 8 - a[0]) % 8, 1, "line {y}");
    }
    // Without the change, it's only black.
    s.command("set_machine", &json!({"wrx": false})).unwrap();
    s.c.run(u64::MAX, true);
    s.c.run(u64::MAX, true);
    assert_eq!(ink(&*s.c, 100..200, 100..101), 100);
}

#[test]
fn characters_of_your_own() {
    let mut c = on(Model::Zx81);
    assert!(c.configure(&json!({"characters": "qs"})).unwrap());
    run(&mut *c, 3.0);
    enter(&mut *c, "PRINT \"A\"\n");
    let at = |c: &dyn Computer| ink(c, 48..56, 48..56);
    let usual = at(&*c);
    for i in 0..8 {
        c.poke(0x8400 + 0x26 * 8 + i, 0xFF);
    }
    run(&mut *c, 0.1);
    assert_eq!((usual, at(&*c)), (18, 64));
}

#[test]
fn sound_from_the_zon_x() {
    let mut s = Session::new(roms(), Model::Zx81).unwrap();
    s.command("set_machine", &json!({"zonx": true})).unwrap();
    assemble(&mut s, "
        org $4082
start:  ld hl,table
        ld b,4
next:   ld a,(hl)
        inc hl
        out ($df),a
        ld a,(hl)
        inc hl
        out ($0f),a
        djnz next
        ret
table:  db 0,100, 1,0, 7,$3e, 8,15");
    run(&mut *s.c, 5.0);
    s.c.sound().output.clear();
    run(&mut *s.c, 1.0);
    let left: Vec<i16> = s.c.sound().output.iter().step_by(2).copied().collect();
    let rises = left.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
    // 1.625 MHz over 16 times 100.
    assert!((1010..=1021).contains(&rises), "{rises}");
}

#[test]
fn the_debugger_follows_basic() {
    for (m, sub) in [(Model::Zx81, "GOSUB"), (Model::Zx80, "GO SUB")] {
        let mut s = Session::new(roms(), m).unwrap();
        run(&mut *s.c, 3.0);
        s.c.set_listing(&format!("10 LET A=5\n20 {sub} 100\n30 LET B=C\n100 LET A$=\"HI\"\n110 RETURN")).unwrap();
        s.command("add_breakpoint", &json!({"kind": "basic", "line": 100})).unwrap();
        s.command("add_breakpoint", &json!({"kind": "basic_error"})).unwrap();
        s.c.type_text("RUN\n");
        assert!((0..500).any(|_| s.run(65_000) == Stop::Debugger));
        assert_eq!((s.c.basic_line(), s.c.basic_depth()), (Some(100), 1), "{m:?}");
        assert!((0..500).any(|_| s.run(65_000) == Stop::Debugger));
        let why = s.command("stop_reason", &Value::Null).unwrap();
        assert!(why["text"].as_str().unwrap().contains("Undefined variable (2), in line 30"), "{why}");
        let v = s.c.variables();
        let v: Vec<_> = v.iter().map(|v| (v.name.as_str(), v.value.as_str())).collect();
        assert_eq!(v, [("A", "5"), ("A$", "\"HI\"")]);
        // Back to where line 100 was reached.
        s.command("reverse_continue", &Value::Null).unwrap();
        assert_eq!(s.c.basic_line(), Some(100));
        assert_eq!(s.c.variables().len(), 1);
    }
}

#[test]
fn variables_of_every_kind() {
    let mut c = on(Model::Zx81);
    c.set_listing("10 LET LONG1=-2.5\n20 DIM A(2,2)\n30 LET A(1,2)=7\n40 DIM B$(2,3)\n50 LET B$(2)=\"XY\"\n60 FOR I=1 TO 9 STEP 2\n70 LET BIG=2**100").unwrap();
    enter(&mut *c, "RUN\n");
    let v: Vec<String> = c.variables().iter().map(|v| format!("{}={}", v.name, v.value)).collect();
    assert_eq!(v, ["LONG1=-2.5", "A(2,2)=0, 7, 0, 0", "B$(2,3)=\"   \", \"XY \"", "I=1 TO 9 STEP 2, at line 60", "BIG=1.2676506E30"]);
}

#[test]
fn states_and_replays_are_exact() {
    for m in [Model::Zx80, Model::Zx81, Model::Ts1000] {
        let mut c = on(m);
        c.configure(&json!({"zonx": true})).unwrap();
        c.set_listing("10 LET A=1\n20 PRINT A;\n30 LET A=A+1\n40 GOTO 20").unwrap();
        c.type_text("RUN\n");
        run(&mut *c, 0.7);
        let state = c.save_state();
        run(&mut *c, 3.3);
        let end = c.save_state();
        let mut d = build(m, &roms()).unwrap();
        d.load_state(&state).unwrap();
        assert!(d.save_state() == state, "{m:?}");
        // An instruction at a time comes to the same.
        while d.now() < c.now() {
            d.step();
        }
        assert!(d.save_state() == end, "{m:?}");
        d.compose();
        c.compose();
        assert!(d.picture().pixels == c.picture().pixels);
        // A damaged one changes nothing.
        assert!(d.load_state(&state[..state.len() - 9]).is_err());
        assert!(d.save_state() == end);
    }
}

#[test]
fn other_roms_and_memory() {
    // The 8K ROM in a ZX80 has everything but SLOW.
    let mut c = on(Model::Zx80);
    assert!(c.configure(&json!({"rom": "zx81", "ram": "16"})).unwrap());
    run(&mut *c, 4.0);
    enter(&mut *c, "PRINT SIN 0+1.5\n");
    shows(&*c, "1.5");
    let mut c = on(Model::Zx81);
    for (ram, top) in [(1, 0x4400), (2, 0x4800), (16, 0x8000), (48, 0x8000)] {
        c.configure(&json!({"ram": ram, "rom": "zx81-550"})).unwrap();
        run(&mut *c, 4.0);
        assert_eq!(c.peek(0x4004) as u32 | (c.peek(0x4005) as u32) << 8, top);
        enter(&mut *c, "10 PRINT 3*7\nRUN\n");
        shows(&*c, "21");
        assert_eq!(c.peek(0xC000 + 0x7D), if ram == 48 { 0 } else { c.peek(0x407D) });
        assert_eq!(list(&*c), ["10 PRINT 3*7"]);
    }
    // The first edition's names are where its routines are.
    let l = c.system_symbols();
    let at = |n: &str| l.iter().find(|s| s.1 == n).unwrap().0;
    assert_eq!((at("DIM"), at("CHARACTERS")), (0x1405, 0x1E00));
}

#[test]
fn break_stops_a_program() {
    let mut s = Session::new(roms(), Model::Zx81).unwrap();
    run(&mut *s.c, 3.0);
    s.c.set_listing("10 GOTO 10").unwrap();
    enter(&mut *s.c, "RUN\n");
    assert_eq!(s.c.basic_line(), Some(10));
    for keys in [json!(["space"]), json!([])] {
        s.command("keys", &json!({"keys": keys})).unwrap();
        run(&mut *s.c, 0.5);
    }
    assert_eq!(s.c.basic_line(), None);
    shows(&*s.c, "D/10");
}

/// Nor is a program that's waiting for a key loading.
#[test]
fn waiting_for_a_key_is_not_loading() {
    let mut c = on(Model::Zx81);
    // LOOP: CALL KEYBOARD: LD A,L: INC A: JR Z,LOOP, and the same without the ROM.
    for code in [&[0xCDu8, 0xBB, 0x02, 0x7D, 0x3C, 0x28, 0xF9][..], &[0xAF, 0xDB, 0xFE, 0x2F, 0xE6, 0x1F, 0x28, 0xF8]] {
        for (i, b) in code.iter().enumerate() {
            c.poke(0x4300 + i as u32, *b);
        }
        c.set_register("pc", 0x4300);
        for _ in 0..30 {
            run(&mut *c, 0.1);
            assert_eq!(c.lights() & 0x81, 0);
        }
    }
}
