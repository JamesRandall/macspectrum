//! The QL, with Minerva: started, typed at and looked at as a person would.

use serde_json::{json, Value};
use sinclair_core::computer::*;
use sinclair_core::keys::named;
use sinclair_core::m68k::{Bus, Cpu, Model as M68k};
use sinclair_core::ql::disassemble;
use sinclair_core::session::Session;

fn roms() -> Roms {
    Roms { folder: concat!(env!("CARGO_MANIFEST_DIR"), "/../resources/roms").into() }
}
fn wait(c: &mut dyn Computer, seconds: f64) {
    let to = c.now() + (seconds * c.hz() as f64) as u64;
    c.run(to, false);
}
fn press(c: &mut dyn Computer, keys: &[&str]) {
    let mut i = [0; INPUT];
    for k in keys.iter().flat_map(|k| named(Family::Ql, k).unwrap()) {
        i[*k as usize >> 4] |= 1 << (k & 7);
    }
    c.set_input(i);
    wait(c, 0.2);
    c.set_input([0; INPUT]);
}
/// Types, and waits until it's been seen to.
fn say(c: &mut dyn Computer, t: &str, seconds: f64) {
    c.type_text(t);
    while c.is_typing() {
        wait(c, 0.1);
    }
    wait(c, seconds);
}
/// Switched on, and through the start screen with a function key.
fn ql(key: &str) -> Box<dyn Computer> {
    let mut c = build(Model::Ql, &roms()).unwrap();
    wait(&mut *c, 5.0);
    assert!(c.screen_text().join("\n").contains("F1/F2 sets monitor/TV"), "{:?}", c.screen_text());
    press(&mut *c, &[key]);
    wait(&mut *c, 3.0);
    c
}
fn text(c: &dyn Computer) -> String {
    c.screen_text().join("\n")
}
/// What's at a dot of the 512 by 256.
fn dot(c: &mut dyn Computer, x: usize, y: usize) -> u32 {
    c.compose();
    let p = c.picture();
    p.pixels[(y + (p.height - 256) / 2) * p.width + (p.width - 512) / 2 + x]
}
const RED: u32 = rgb(255, 0, 0);
const GREEN: u32 = rgb(0, 255, 0);
const BLUE: u32 = rgb(0, 0, 255);
const WHITE: u32 = rgb(255, 255, 255);

#[test]
fn it_starts_and_does_sums() {
    let mut c = ql("f1");
    say(&mut *c, "PRINT 2+2,1/3,1E7,.05,\"£5\";CHR$(182);CHR$(191)\n", 1.0);
    let t = text(&*c);
    for s in ["4 ", ".3333333", "1e7", "5e-2", "£5§↓", "PRINT 2+2,1/3"] {
        assert!(t.contains(s), "{s} isn’t in {t}");
    }
}

#[test]
fn both_modes_draw_in_their_colours() {
    let mut c = ql("f1");
    say(&mut *c, "MODE 4:WINDOW 512,256,0,0:PAPER 4:CLS:BLOCK 100,50,200,100,2:BLOCK 10,10,0,0,7\n", 2.0);
    assert_eq!((dot(&mut *c, 5, 5), dot(&mut *c, 250, 120), dot(&mut *c, 299, 149), dot(&mut *c, 300, 150)), (WHITE, RED, RED, GREEN));
    assert_eq!(c.register("mode"), Some(4));
    say(&mut *c, "MODE 8:WINDOW 512,256,0,0:PAPER 1:CLS:BLOCK 100,50,200,100,6:BLOCK 10,10,0,0,3\n", 2.0);
    assert_eq!(c.register("mode"), Some(8));
    assert_eq!((dot(&mut *c, 5, 5), dot(&mut *c, 250, 120), dot(&mut *c, 400, 200)), (rgb(255, 0, 255), rgb(255, 255, 0), BLUE));
    // Flashing: ink and paper, then only paper.
    say(&mut *c, "PAPER 0:CLS:INK 7:FLASH 1:PRINT \"HHHH\":FLASH 0\n", 1.0);
    let mut seen = [false; 2];
    for _ in 0..40 {
        let lit = (0..96).any(|x| dot(&mut *c, x, 5) == WHITE);
        seen[lit as usize] = true;
        wait(&mut *c, 0.02);
    }
    assert_eq!(seen, [true, true]);
}

#[test]
fn a_program_is_seen_from_outside() {
    let mut c = build(Model::Ql, &roms()).unwrap();
    let program = "10 a=5:b$=\"Hi £\":DIM c(3,2),d$(2,10),e%(5)\n20 FOR i=1 TO 3:show i\n30 GO SUB 100:STOP\n60 DEFine PROCedure show(n)\n70 LOCal k%\n80 IF n=3 THEN PAUSE\n85 PRINT \"show \";n!b$\\1.5e20;-3;300;40000\n90 END DEFine show\n100 PAUSE\n110 RETurn\n";
    assert_eq!(c.set_listing(program), Ok(10));
    let back: String = c.listing().iter().map(|l| format!("{} {}\n", l.number, l.text)).collect();
    assert_eq!(back, program);
    assert_eq!(c.basic_line(), None);
    say(&mut *c, "RUN\n", 2.0);
    assert_eq!((c.basic_line(), c.basic_depth()), (Some(80), 1));
    let find = |c: &dyn Computer, n: &str| c.variables().into_iter().find(|v| v.name == n).map(|v| v.value);
    assert_eq!(find(&*c, "a").as_deref(), Some("5"));
    assert_eq!(find(&*c, "b$").as_deref(), Some("\"Hi £\""));
    assert_eq!(find(&*c, "i").as_deref(), Some("3"));
    assert!(find(&*c, "c").unwrap().starts_with("(3,2) 0, 0"));
    assert_eq!(find(&*c, "e%").as_deref(), Some("(5) 0, 0, 0, 0, 0, 0"));
    press(&mut *c, &["x"]);
    wait(&mut *c, 1.0);
    assert_eq!((c.basic_line(), c.basic_depth()), (Some(100), 1));
    press(&mut *c, &["x"]);
    wait(&mut *c, 1.0);
    assert_eq!((c.basic_line(), c.basic_depth()), (None, 0));
    // With no line numbers it's given some, and nonsense is noticed.
    assert_eq!(c.set_listing("x=1\nPRINT x\n"), Ok(2));
    assert_eq!(c.listing()[1].number, 110);
    assert!(c.set_listing("10 PRINT 1\n20 foo bar(\n").unwrap_err().contains("line 20"));
}

#[test]
fn the_debugger_stops_at_lines_and_errors() {
    let mut s = Session::new(roms(), Model::Ql).unwrap();
    s.command("set_listing", &json!({"text": "10 a=1\n20 a=a+1:b=a*2\n30 PRINT a/0\n"})).unwrap();
    s.command("add_breakpoint", &json!({"kind": "basic", "line": 20})).unwrap();
    s.command("add_breakpoint", &json!({"kind": "basic_error"})).unwrap();
    s.command("type", &json!({"text": "RUN\n"})).unwrap();
    let run = |s: &mut Session| (0..400).any(|_| s.run(s.c.frame_cycles()) == Stop::Debugger);
    assert!(run(&mut s));
    assert_eq!(s.c.statement(), Some(Statement { line: 20, number: 1 }));
    assert!(s.c.variables().iter().any(|v| v.name == "a" && v.value == "1"));
    assert!(run(&mut s));
    assert_eq!(s.c.basic_error().as_deref(), Some("Overflow"));
    assert!(s.c.variables().iter().any(|v| v.name == "b" && v.value == "4"));
    // Watching memory, and the hardware's names.
    let sv = s.command("evaluate", &json!({"expression": "SV_POLLM"}));
    assert!(sv.is_ok(), "{sv:?}");
    assert_eq!(s.c.port_name(0x18063), "the ZX8301’s display control");
}

#[test]
fn microdrives_keep_what_is_saved() {
    let mut c = ql("f1");
    c.drive(&json!({"do": "blank", "drive": 0, "title": "Work"})).unwrap();
    say(&mut *c, "10 PRINT \"kept\"\n20 REMark 2\nSAVE mdv1_prog\nDIR mdv1_\n", 20.0);
    let t = text(&*c);
    assert!(t.contains("Work") && t.contains("250/253 sectors") && t.contains("prog"), "{t}");
    let writes = c.drive_writes(0);
    assert!(writes > 0);
    let v = c.drive(&json!({"drive": 0})).unwrap();
    assert_eq!(v["files"][0]["name"], "prog");
    assert_eq!(v["freeSectors"], 250);
    let v = c.drive(&json!({"drive": 0, "do": "extract", "file": "prog", "text": true})).unwrap();
    assert_eq!(v["text"], "10 PRINT \"kept\"\n20 REMark 2\n");
    // The file for it goes in another QL.
    let image = c.drive_image(0).unwrap();
    assert_eq!(image.len(), 174_930);
    let mut d = ql("f2");
    assert_eq!(d.knows("work.mdv", &image), Some("microdrive"));
    d.insert("work.mdv", &image, 1, false, &Value::Null).unwrap();
    assert_eq!(d.drive_image(1).unwrap(), image);
    say(&mut *d, "LRUN mdv2_prog\n", 14.0);
    assert!(text(&*d).contains("kept"), "{}", text(&*d));
    assert_eq!(d.listing().len(), 2);
    // Protected, it isn't changed.
    d.drive(&json!({"do": "protect", "drive": 1})).unwrap();
    say(&mut *d, "DELETE mdv2_prog\n", 12.0);
    assert_eq!(d.drive_writes(1), 0);
    assert_eq!(d.drive_image(1).unwrap(), image);
}

#[test]
fn format_makes_a_cartridge() {
    let mut c = ql("f1");
    c.drive(&json!({"do": "blank", "drive": 1})).unwrap();
    say(&mut *c, "FORMAT mdv2_Fred\n", 40.0);
    let t = text(&*c);
    assert!(t.contains("sectors") && !t.contains("failed"), "{t}");
    let v = c.drive(&json!({"drive": 1})).unwrap();
    assert_eq!(v["title"], "Fred");
    let good = v["sectors"].as_u64().unwrap();
    assert!((240..255).contains(&good) && t.contains(&format!("{good}/")), "{good} {t}");
}

#[test]
fn files_go_in_and_out_of_cartridges() {
    let dir = std::env::temp_dir().join(format!("macspectrum-ql-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Fills the screen, for ever: LEA $20000,A0; MOVE.W #$3FFF,D0; ADDQ.W #1,(A0)+; DBRA; BRA.
    let mut code = vec![0x41, 0xF9, 0, 2, 0, 0, 0x30, 0x3C, 0x3F, 0xFF, 0x30, 0xFC, 0x00, 0xFF, 0x51, 0xC8, 0xFF, 0xFA, 0x60, 0xEC];
    code.extend(b"XTcc\0\0\x02\0");
    std::fs::write(dir.join("fill.exe"), &code).unwrap();
    std::fs::write(dir.join("boot"), "100 PRINT \"£\"\n110 EXEC_W mdv1_fill\n").unwrap();
    let big: String = (1..1200).map(|i| format!("{i} REMark number {i}\n")).collect();
    std::fs::write(dir.join("big.bas"), &big).unwrap();
    let mut c = build(Model::Ql, &roms()).unwrap();
    c.drive(&json!({"do": "blank"})).unwrap();
    let path = |n: &str| dir.join(n).to_string_lossy().into_owned();
    c.drive(&json!({"do": "add", "from": path("big.bas")})).unwrap();
    c.drive(&json!({"do": "add", "from": path("boot")})).unwrap();
    let v = c.drive(&json!({"do": "add", "from": path("fill.exe")})).unwrap();
    assert_eq!((v["files"][2]["name"].as_str(), v["files"][2]["type"].as_u64(), v["files"][2]["dataSpace"].as_u64()), (Some("fill_exe"), Some(1), Some(512)));
    c.drive(&json!({"do": "rename", "file": "fill_exe", "to": "fill"})).unwrap();
    c.drive(&json!({"do": "extract", "file": "big_bas", "to": path("out")})).unwrap();
    assert_eq!(std::fs::read(path("out")).unwrap(), big.as_bytes());
    let free = v["freeSectors"].as_u64().unwrap();
    let v = c.drive(&json!({"do": "delete", "file": "big_bas"})).unwrap();
    assert_eq!(v["freeSectors"].as_u64().unwrap(), free + (big.len() as u64 + 64).div_ceil(512));
    assert!(c.drive(&json!({"do": "delete", "file": "nothing"})).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
    // It boots, and the program runs with nobody touching anything.
    let image = c.drive_image(0).unwrap();
    c.insert("game.mdv", &image, 0, true, &Value::Null).unwrap();
    wait(&mut *c, 32.0);
    assert_eq!((dot(&mut *c, 0, 250), dot(&mut *c, 505, 0)), (RED, RED));
}

#[test]
fn it_prints_and_beeps() {
    let mut c = ql("f1");
    say(&mut *c, "OPEN#3,ser1:PRINT#3,\"to paper\":CLOSE#3\n", 2.0);
    let printed: Vec<u8> = c.printer().kept.iter().filter_map(|p| if let Printed::Byte(b) = p { Some(*b) } else { None }).collect();
    assert_eq!(printed, b"to paper\n");
    c.sound().output.clear();
    say(&mut *c, "BEEP 20000,10\n", 0.3);
    c.sound().output.clear();
    wait(&mut *c, 0.2);
    let v: Vec<i16> = c.sound().output.iter().step_by(2).copied().collect();
    let hz = v.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count() as f64 / 0.2;
    // 11458 / (pitch + 10.6), near enough.
    assert!((540.0..575.0).contains(&hz), "{hz}");
    let mut beeping = true;
    for _ in 0..20 {
        wait(&mut *c, 0.1);
        beeping = c.hardware()["sound"]["on"] == true;
    }
    assert!(!beeping);
}

#[test]
fn states_go_back_exactly() {
    let mut c = ql("f1");
    c.drive(&json!({"do": "blank"})).unwrap();
    say(&mut *c, "10 REPeat l:PRINT RND(1 TO 9);:BEEP 0,RND(99):IF KEYROW(1):SAVE mdv1_x\nRUN\n", 0.5);
    let (state, parts, at) = (c.save_state(), c.parts(), c.now());
    let there = |c: &mut dyn Computer, stepping: bool| {
        let mut i = [0; INPUT];
        i[1] = 1 << 6;
        c.set_input(i);
        let to = at + 6 * c.hz();
        if stepping {
            while c.now() < to {
                c.step();
            }
        } else {
            c.run(to, false);
        }
        c.compose();
        (c.now(), c.save_state(), c.drive_image(0), c.picture().pixels.clone())
    };
    let first = there(&mut *c, false);
    assert!(c.drive_writes(0) > 0 || c.lights() & 4 != 0);
    c.load_state(&state).unwrap();
    c.set_parts(&parts);
    assert!(c.save_state() == state);
    let second = there(&mut *c, true);
    assert!(first == second);
    // Another machine picks it up, and a bad one changes nothing.
    let mut d = build(Model::Ql, &roms()).unwrap();
    d.configure(&json!({"memory": 640})).unwrap();
    d.load_state(&state).unwrap();
    d.set_parts(&parts);
    assert!(there(&mut *d, false) == first);
    let now = d.save_state();
    assert!(d.load_state(&state[..state.len() - 5]).is_err());
    assert!(d.save_state() == now);
}

#[test]
fn it_takes_more_memory_and_a_cartridge() {
    let mut c = build(Model::Ql, &roms()).unwrap();
    assert!(c.configure(&json!({"memory": 640})).unwrap());
    assert!(!c.configure(&json!({"memory": 640})).unwrap());
    assert!(c.configure(&json!({"memory": 12})).is_err());
    // A cartridge says who it is as the QL starts, and has nothing else to do.
    let mut rom = vec![0x4A, 0xFB, 0, 1, 0, 0, 0, 0];
    rom.extend(b"\0\x0AHello ROM\n");
    c.insert("test.rom", &rom, 0, false, &Value::Null).unwrap();
    assert_eq!(c.peek(0xC000), 0x4A);
    // (Testing all that memory takes a while.)
    let mut seen = false;
    for _ in 0..40 {
        wait(&mut *c, 0.5);
        let t = text(&*c);
        seen |= t.contains("F1/F2") && t.contains("Hello ROM");
        if seen {
            break;
        }
    }
    assert!(seen);
    let ramt = (0..4).fold(0u32, |v, i| v << 8 | c.peek(0x28020 + i) as u32);
    assert_eq!(ramt, 0xC0000);
}

#[test]
fn joysticks_press_keys() {
    let mut c = ql("f1");
    say(&mut *c, "10 REPeat l:AT 0,0:PRINT KEYROW(0)!KEYROW(1);\"  \"\nRUN\n", 1.0);
    let mut i = [0; INPUT];
    (i[JOYSTICK], i[JOYSTICK + 1]) = (1 | 16, 8);
    c.set_input(i);
    wait(&mut *c, 0.5);
    // Up is bit 2 of row 1 and space bit 6; the other's right is F3, bit 4 of row 0.
    assert!(text(&*c).contains("16 68"), "{}", text(&*c));
}

#[test]
fn instructions_read_as_motorola_wrote_them() {
    let cases: &[(&str, &str)] = &[
        ("4E71", "nop"), ("4E75", "rts"), ("4E73", "rte"), ("4E41", "trap #1"), ("4E722700", "stop #$2700"), ("4AFC", "illegal"), ("4E70", "reset"),
        ("7000", "moveq #0,d0"), ("7EFF", "moveq #-1,d7"), ("2F08", "move.l a0,-(a7)"), ("201F", "move.l (a7)+,d0"), ("33FC123400018020", "move.w #$1234,$18020"),
        ("13C000018063", "move.b d0,$18063"), ("3D6E006800C0", "move.w $68(a6),$C0(a6)"), ("2C780004", "movea.l $4.w,a6"), ("41F900020000", "lea $20000,a0"), ("43FA0010", "lea $1012(pc),a1"),
        ("48E7FFFE", "movem.l d0-d7/a0-a6,-(a7)"), ("4CDF7FFF", "movem.l (a7)+,d0-d7/a0-a6"), ("48E7E080", "movem.l d0-d2/a0,-(a7)"), ("4CAE00030010", "movem.w $10(a6),d0-d1"),
        ("6000FFFE", "bra.w $1000"), ("60FE", "bra.s $1000"), ("6106", "bsr.s $1008"), ("670A", "beq.s $100C"), ("51C8FFFC", "dbra d0,$FFE"), ("57C90004", "dbeq d1,$1006"), ("50C0", "st d0"), ("57ED0003", "seq 3(a5)"),
        ("5240", "addq.w #1,d0"), ("5188", "subq.l #8,a0"), ("0C400010", "cmpi.w #$10,d0"), ("00000001", "ori.b #1,d0"), ("027C F8FF", "andi #$F8FF,sr"), ("0A3C0001", "eori #1,ccr"),
        ("08110003", "btst #3,(a1)"), ("0BC0", "bset d5,d0"), ("01090010", "movep.w $10(a1),d0"), ("D0B90002 8000", "add.l $28000,d0"), ("D1C0", "adda.l d0,a0"), ("90FC0004", "suba.w #4,a0"),
        ("D348", "addx.w -(a0),-(a1)"), ("9101", "subx.b d1,d0"), ("C100", "abcd d0,d0"), ("8308", "sbcd -(a0),-(a1)"), ("4800", "nbcd d0"), ("C0C1", "mulu d1,d0"), ("81FC0003", "divs #3,d0"),
        ("C141", "exg d0,d1"), ("C149", "exg a0,a1"), ("C189", "exg d0,a1"), ("B0C1", "cmpa.w d1,a0"), ("B109", "cmpm.b (a1)+,(a0)+"), ("B340", "eor.w d1,d0"), ("B041", "cmp.w d1,d0"),
        ("E248", "lsr.w #1,d0"), ("E1A0", "asl.l d0,d0"), ("E0D0", "asr.w (a0)"), ("E59A", "rol.l #2,d2"), ("E2B1", "roxr.l d1,d1"), ("4840", "swap d0"), ("4880", "ext.w d0"), ("48C0", "ext.l d0"),
        ("4850", "pea (a0)"), ("4E56FFF0", "link a6,#-$10"), ("4E5E", "unlk a6"), ("4E60", "move a0,usp"), ("4E69", "move usp,a1"), ("40C0", "move sr,d0"), ("46FC2700", "move #$2700,sr"), ("44C0", "move d0,ccr"),
        ("4EB04000", "jsr 0(a0,d4.w)"), ("4EFB0002", "jmp $1004(pc,d0.w)"), ("4ED0", "jmp (a0)"), ("4190", "chk (a0),d0"), ("4AC0", "tas d0"), ("4A2E007C", "tst.b $7C(a6)"), ("4298", "clr.l (a0)+"),
        ("4236A8FE", "clr.b -2(a6,a2.l)"), ("4E7A0801", "dc.w $4E7A"), ("A000", "dc.w $A000"), ("4AFB", "dc.w $4AFB"),
    ];
    for (code, want) in cases {
        let b = sinclair_core::session::unhex(code).unwrap();
        let word = |a: u32| (0..2).fold(0, |v, i| v << 8 | b.get((a - 0x1000) as usize + i).copied().unwrap_or(0) as u16);
        let i = disassemble(0x1000, &|a| if a >= 0x1000 { word(a) } else { 0 }, &|_| None);
        assert_eq!(&i.text, want, "{code}");
        assert_eq!(i.bytes.len(), if want.starts_with("dc.w") { 2 } else { b.len() }, "{code}");
    }
    let named = disassemble(0, &|a| [0x4EB9, 0, 0x1234].get(a as usize / 2).copied().unwrap_or(0), &|a| (a == 0x1234).then(|| "MM.ALCHP".into()));
    assert_eq!((named.text.as_str(), named.target, named.is_call), ("jsr MM.ALCHP", Some(0x1234), true));
}

/// Memory and nothing else.
struct Plain(Vec<u8>);
impl Bus for Plain {
    fn read8(&mut self, a: u32) -> u8 {
        self.0[a as usize & 0xFFFF]
    }
    fn read16(&mut self, a: u32) -> u16 {
        (self.read8(a) as u16) << 8 | self.read8(a + 1) as u16
    }
    fn read32(&mut self, a: u32) -> u32 {
        (self.read16(a) as u32) << 16 | self.read16(a + 2) as u32
    }
    fn write8(&mut self, a: u32, v: u8) {
        self.0[a as usize & 0xFFFF] = v;
    }
    fn write16(&mut self, a: u32, v: u16) {
        self.write8(a, (v >> 8) as u8);
        self.write8(a + 1, v as u8);
    }
    fn write32(&mut self, a: u32, v: u32) {
        self.write16(a, (v >> 16) as u16);
        self.write16(a + 2, v as u16);
    }
    fn fetch(&mut self, a: u32, _: bool) -> u16 {
        self.read16(a)
    }
    fn idle(&mut self, _: u32) {}
    fn ipl(&self) -> u8 {
        0
    }
}

/// Every first word there is: the disassembler and the processor agree which are instructions, and how long each is.
#[test]
fn the_disassembler_agrees_with_the_processor() {
    let mut b = Plain(vec![0; 0x10000]);
    let mut wrong = vec![];
    for op in 0..=0xFFFFu16 {
        b.0[..0x400].iter_mut().enumerate().for_each(|(i, v)| *v = [0, 0, 0x90, 0][i % 4]);
        b.0[0x1000..0x1010].fill(0);
        b.write16(0x1000, op);
        // (Even addresses, a divisor and something in range for CHK, whatever it does.)
        for w in 1..5 {
            b.write16(0x1000 + 2 * w, 0x0010);
        }
        let i = disassemble(0x1000, &|a| u16::from_be_bytes([b.0[a as usize & 0xFFFF], b.0[a as usize + 1 & 0xFFFF]]), &|_| None);
        let mut c = Cpu::new(M68k::M68000, false);
        for r in 0..8 {
            (c.d[r], c.a[r]) = (0x10, 0x4000 + 0x100 * r as u32);
        }
        c.set_pc(&mut b, 0x1000);
        let before = c.exceptions;
        c.step(&mut b);
        let refused = c.exceptions != before && matches!(c.vector, 4 | 10 | 11);
        let word = i.text.split([' ', '.']).next().unwrap();
        if refused != (word == "dc" || word == "illegal") {
            wrong.push(format!("{op:04X} {}: the processor {}", i.text, if refused { "refuses" } else { "takes it" }));
        }
        let goes = matches!(word, "jmp" | "jsr" | "rts" | "rte" | "rtr" | "trap" | "stop" | "trapv" | "chk") || word.starts_with('b') && i.target.is_some() || word.starts_with("db");
        if !refused && !goes && c.exceptions == before && c.pc != 0x1000 + i.bytes.len() as u32 {
            wrong.push(format!("{op:04X} {}: {} bytes, not {}", i.text, i.bytes.len(), c.pc - 0x1000));
        }
    }
    assert!(wrong.is_empty(), "{} wrong: {:#?}", wrong.len(), &wrong[..wrong.len().min(20)]);
}

#[test]
fn two_share_a_network() {
    let mut l: Vec<Session> = (0..2).map(|_| Session::new(roms(), Model::Ql).unwrap()).collect();
    l[0].command("set_listing", &json!({"text": "10 REMark over the wire\n"})).unwrap();
    l[1].command("set_listing", &json!({"text": "10 PRINT 1\n"})).unwrap();
    l[0].command("type", &json!({"text": "NET 1:SAVE neto_2\n"})).unwrap();
    l[1].command("type", &json!({"text": "NET 2:LOAD neti_1\n"})).unwrap();
    let (a, b) = l.split_at_mut(1);
    sinclair_core::network::run(&mut [&mut a[0], &mut b[0]], 12.0);
    assert_eq!(l[1].c.listing()[0].text, "REMark over the wire");
}

#[test]
fn a_zip_of_files_becomes_a_cartridge() {
    // One stored file, with the QL's own header in its extra field to say it's a program.
    let (name, code) = (b"go_exe", [0x4E, 0x75u8]);
    let mut extra = vec![0x4A, 0xFB, 72, 0];
    extra.extend(b"QDOS02\0\0");
    let mut header = [0u8; 64];
    (header[3], header[5], header[8]) = (66, 1, 4);
    extra.extend(header);
    let sizes = [2u8, 0, 0, 0, 2, 0, 0, 0, 6, 0];
    let mut z = b"PK\x03\x04\x14\0\0\0\0\0\0\0\0\0\0\0\0\0".to_vec();
    z.extend(sizes);
    z.extend([0, 0]);
    z.extend(name);
    z.extend(code);
    let at = z.len() as u8;
    z.extend(b"PK\x01\x02\x14\0\x14\0\0\0\0\0\0\0\0\0\0\0\0\0");
    z.extend(sizes);
    z.extend([extra.len() as u8, 0]);
    z.extend([0; 14]);
    z.extend(name);
    z.extend(&extra);
    let long = z.len() as u8 - at;
    z.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
    z.extend([long, 0, 0, 0, at, 0, 0, 0, 0, 0]);
    let mut c = build(Model::Ql, &roms()).unwrap();
    assert!(sinclair_core::ql::is_zip(&z));
    c.insert("tools.zip", &z, 0, false, &Value::Null).unwrap();
    let v = c.drive(&json!({"drive": 0})).unwrap();
    assert_eq!((v["title"].as_str(), v["files"][0]["name"].as_str(), v["files"][0]["dataSpace"].as_u64()), (Some("tools"), Some("go_exe"), Some(1024)));
}
