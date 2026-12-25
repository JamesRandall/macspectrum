//! What the Spectrum's doing, for people to read.

use super::*;
use crate::computer::Region;
use crate::disc::Disc;
use crate::media::extension;
use serde_json::{json, Value};

const NOTES: [&str; 12] = ["C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B"];

impl Spectrum {
    pub(super) fn text_now(&self) -> Vec<String> {
        let b = &self.bus;
        let screen = &b.mem[b.screen..b.screen + 0x1800];
        let own = b.word(0x5C36).wrapping_add(0x100);
        let rom = ROM + b.basic_page() * 0x4000 + 0x3D00;
        let shape = |f: &dyn Fn(usize) -> u8, c: usize| -> [u8; 8] { std::array::from_fn(|i| f(c * 8 + i)) };
        let udg = b.word(0x5C7B);
        let mut fonts: std::collections::HashMap<[u8; 8], char> = std::collections::HashMap::new();
        // (Those put in first win: the ROM's, then the program's own.)
        for c in 0..96 {
            fonts.entry(shape(&|i| b.mem[rom + i], c)).or_insert(zxbasic::character(c as u8 + 32));
        }
        for c in 0..96 {
            fonts.entry(shape(&|i| b.peek(own.wrapping_add(i as u16)), c)).or_insert(zxbasic::character(c as u8 + 32));
        }
        for g in 1..16u8 {
            let half = |bits: u8| if bits & 1 != 0 { 0x0F } else { 0 } | if bits & 2 != 0 { 0xF0 } else { 0 };
            fonts.entry(std::array::from_fn(|i| if i < 4 { half(g) } else { half(g >> 2) })).or_insert(zxbasic::character(0x80 + g));
        }
        for c in 0..21 {
            fonts.entry(shape(&|i| b.peek(udg.wrapping_add(i as u16)), c)).or_insert(zxbasic::character(0x90 + c as u8));
        }
        (0..24).map(|y| (0..32).map(|x| {
            let s: [u8; 8] = std::array::from_fn(|i| screen[(y & 0x18) << 8 | i << 8 | (y & 7) << 5 | x]);
            fonts.get(&s).or_else(|| fonts.get(&s.map(|v| !v))).copied().unwrap_or('·')
        }).collect::<String>().trim_end().to_string()).collect()
    }

    pub(super) fn regions_now(&self) -> Vec<Region> {
        let b = &self.bus;
        let mut l = vec![Region { name: "As the CPU sees it".into(), start: 0, length: 0x10000, writable: true }];
        let mut add = |name: String, at: usize, length: usize| l.push(Region { name, start: 0x10000 + at as u32, length: length as u32, writable: at < KEPT });
        let banks: Vec<usize> = match b.model { _ if b.is_128() => (0..8).collect(), Model::Spectrum16 => vec![5], _ => vec![5, 2, 0] };
        for n in banks {
            add(if b.is_128() { format!("Bank {n}") } else { format!("RAM from ${:04X}", match n { 5 => 0x4000, 2 => 0x8000, _ => 0xC000 }) }, n * 0x4000, 0x4000);
        }
        for p in 0..if b.is_plus3() { 4 } else if b.is_128() { 2 } else { 1 } {
            add(if b.is_128() { format!("ROM {p}") } else { "ROM".into() }, ROM + p * 0x4000, 0x4000);
        }
        if b.fitted.if1 {
            add("Interface 1’s ROM".into(), IF1_ROM, 0x2000);
        }
        if b.fitted.disc > 0 {
            add("Disc interface’s ROM".into(), DISC_ROM, if b.fitted.disc == 3 { 0x4000 } else { 0x2000 });
            if b.fitted.disc < 3 {
                add("Disc interface’s RAM".into(), DISC_RAM, 0x2000);
            }
        }
        if b.own.multiface.is_some() {
            add("Multiface’s ROM".into(), FACE_ROM, 0x2000);
            add("Multiface’s RAM".into(), FACE_RAM, 0x2000);
        }
        if b.own.cartridge.is_some() {
            add("Cartridge".into(), CARTRIDGE, 0x4000);
        }
        l
    }
    pub(super) fn place_of(&self, a: u32) -> String {
        if a >= 0x10000 {
            return self.regions_now().iter().rfind(|r| (r.start..r.start + r.length).contains(&a)).map_or("Nothing".into(), |r| r.name.clone());
        }
        let b = &self.bus;
        match b.map[a as usize >> 13] {
            m if m < DISC_RAM => if b.is_128() { format!("Bank {}", m / 0x4000) } else { "RAM".into() },
            DISC_RAM => "Disc interface’s RAM".into(),
            FACE_RAM => "Multiface’s RAM".into(),
            NOTHING => "Nothing".into(),
            IF1_ROM => "Interface 1’s ROM".into(),
            m if m >= CARTRIDGE => "Cartridge".into(),
            FACE_ROM => "Multiface’s ROM".into(),
            m if m >= DISC_ROM => "Disc interface’s ROM".into(),
            m => if b.is_128() { format!("ROM {}", (m - ROM) / 0x4000) } else { "ROM".into() },
        }
    }
    pub(super) fn port_named(&self, p: u16) -> String {
        let b = &self.bus;
        let low = p as u8;
        (match () {
            _ if p & 1 == 0 => "ULA: keyboard, tape, border and beeper",
            _ if b.fitted.if1 && p & 0x18 == 0 => "Microdrive data",
            _ if b.fitted.if1 && p & 0x18 == 8 => "Interface 1 control",
            _ if b.fitted.if1 && p & 0x18 == 0x10 => "Network and RS232",
            _ if b.is_plus3() && p & 0xF002 == 0x1000 => "Paging, disc motor and printer",
            _ if b.model == Model::Plus3 && p & 0xF002 == 0x2000 => "Disc controller’s status",
            _ if b.model == Model::Plus3 && p & 0xF002 == 0x3000 => "Disc controller’s data",
            _ if b.is_plus3() && p & 0xF002 == 0 => "Printer",
            _ if b.has_ay() && p & 0xC002 == 0xC000 => "Sound chip’s register number",
            _ if b.has_ay() && p & 0xC002 == 0x8000 => "Sound chip’s data",
            _ if b.is_128() && p & 0x8002 == 0 => "Memory paging",
            _ if b.fitted.disc > 0 && matches!(low, 0xE3 | 0xEB | 0xF3 | 0xFB | 0xEF | 0xE7 | 0x1B | 0x5B | 0x9B | 0xDB) => "Disc interface",
            _ if b.fitted.zx_printer && p & 4 == 0 => "ZX Printer",
            _ if b.fitted.ula_plus && matches!(p, 0xBF3B | 0xFF3B) => "ULAplus",
            _ if b.fitted.mouse && low == 0xDF => "Kempston Mouse",
            _ if p & 0xE0 == 0 => "Kempston joystick",
            _ => "",
        }).into()
    }

    pub(super) fn hardware_now(&self) -> Value {
        let b = &self.bus;
        let t = &b.video.time;
        let on = |v: bool| if v { "On" } else { "Off" };
        let mut v = json!({
            "ULA": {
                "Line": b.t / t.line, "T state in the frame": b.t, "T state in the line": b.t % t.line, "Border": b.video.border,
                "Beeper": on(b.ula & 0x10 != 0), "Tape out": on(b.ula & 8 != 0), "FLASH": on(b.video.frames & 16 != 0), "Screen at": if b.screen == 5 * 0x4000 { "$4000 (bank 5)" } else { "Bank 7" },
            },
            "Memory": {
                "$0000": self.place_of(0), "$2000": self.place_of(0x2000), "$4000": self.place_of(0x4000), "$8000": self.place_of(0x8000), "$C000": self.place_of(0xC000),
                "Contended": (0..4).filter(|i| b.contended[*i]).map(|i| format!("${:04X}", i * 0x4000)).collect::<Vec<_>>().join(", "),
            },
            "Keyboard": { "Rows": b.keys.iter().map(|k| format!("{:02X}", !k & 0x1F)).collect::<Vec<_>>().join(" ") },
        });
        if b.is_128() {
            v["Memory"]["Port $7FFD"] = json!(format!("${:02X}{}", b.port_7ffd, if b.port_7ffd & 0x20 != 0 { ", locked" } else { "" }));
            if b.is_plus3() {
                v["Memory"]["Port $1FFD"] = json!(format!("${:02X}", b.port_1ffd));
            }
        }
        if b.has_ay() {
            let p = &b.psg;
            let clock = t.hz as f64 / 2.0;
            let mut s = json!({
                "Registers": p.regs.iter().map(|r| format!("{r:02X}")).collect::<Vec<_>>().join(" "), "Selected": p.selected, "Noise period": p.regs[6], "Envelope period": u16::from_le_bytes([p.regs[11], p.regs[12]]), "Envelope shape": p.regs[13], "Envelope level": p.envelope(),
            });
            for i in 0..3 {
                let f = clock / 16.0 / p.period(i).max(1) as f64;
                let n = (12.0 * (f / 440.0).log2()).round() as i32 + 69;
                let level = p.regs[8 + i];
                s[format!("Channel {}", ["A", "B", "C"][i])] = json!(format!(
                    "{}{}, level {}", if p.regs[7] >> i & 1 == 0 { format!("{f:.0} Hz ({}{})", NOTES[n.rem_euclid(12) as usize], n.div_euclid(12) - 1) } else { "no tone".into() },
                    if p.regs[7] >> (i + 3) & 1 == 0 { " with noise" } else { "" }, if level & 16 != 0 { "from the envelope".into() } else { (level & 15).to_string() }
                ));
            }
            v["Sound chip"] = s;
        }
        if b.model == Model::Plus3 {
            v["Disc controller"] = json!({"Motor": on(b.fdc.motor), "Doing": b.fdc.describe(), "Drive A’s track": b.fdc.drives[0].cylinder, "Drive B’s track": b.fdc.drives[1].cylinder, "Steps": b.fdc.steps});
        }
        if b.fitted.disc > 0 {
            v["Disc interface"] = json!({"Paged in": b.over == Over::Disc, "Doing": b.wd.describe(), "Drive": b.wd.drive + 1, "Side": b.wd.side, "Track register": b.wd.track, "Sector register": b.wd.sector, "Drive 1’s track": b.wd.drives[0].cylinder, "Drive 2’s track": b.wd.drives[1].cylinder, "Steps": b.wd.steps});
        }
        if b.fitted.if1 {
            v["Interface 1"] = json!({"Paged in": b.over == Over::If1, "Microdrive running": b.if1.running().map_or("None".into(), |n| (n + 1).to_string()), "Network out": on(b.if1.net_out), "Network in": on(b.if1.net_in)});
        }
        if b.fitted.zx_printer {
            v["ZX Printer"] = json!({"Motor": on(b.zx.is_running())});
        }
        v
    }
}

/// What's in a file, without a machine.
pub fn look(name: &str, d: &[u8]) -> Option<Value> {
    let entries = |l: Vec<files::Entry>| -> Value { l.into_iter().map(|e| json!({"name": e.name, "bytes": e.size, "type": e.kind.map_or(if e.note.is_empty() { "File".into() } else { e.note.clone() }, |k| k.describe())})).collect() };
    let ext = extension(name);
    if Disc::is(d) {
        let x = Disc::open(d).ok()?;
        let (l, free) = files::cpm_list(&x).unwrap_or_default();
        return Some(json!({"kind": "disc", "about": "A +3 disc", "sides": x.sides, "tracks": x.tracks.len() / x.sides, "free": free, "files": entries(l)}));
    }
    if d.starts_with(b"ZXST") || matches!(ext.as_str(), "sna" | "z80") && !crate::media::is_source(d) {
        let s = snapshot::open(&ext, d).ok()?;
        // Its screen, to show.
        let n = if s.is_128 && s.port_7ffd & 8 != 0 { 7 } else { 5 };
        let screen = s.banks.iter().find(|b| b.0 == n).map(|b| b.1[..6912].to_vec());
        return Some(json!({"kind": "snapshot", "about": if s.is_128 { "A 128K snapshot" } else { "A 48K snapshot" }, "pc": s.cpu.pc, "border": s.border, "screen": screen}));
    }
    Some(match ext.as_str() {
        "mdr" => {
            let c = if1::Cartridge::open(d).ok()?;
            let l: Value = c.files().iter().map(|(n, d)| json!({"name": n, "bytes": d.len(), "type": computer::micro_kind(d).map_or("File".into(), |k| k.describe())})).collect();
            json!({"kind": "microdrive", "about": "A Microdrive cartridge", "title": c.title(), "free": c.free(), "files": l})
        }
        "mgt" | "img" => json!({"kind": "disc", "about": "A +D or DISCiPLE disc", "files": entries(files::mgt_list(&wd::plain(d, 10, 512, 1, 2, ext == "img")))}),
        "trd" => json!({"kind": "disc", "about": "A TR-DOS disc", "files": entries(files::trd_list(&wd::plain(d, 16, 256, 1, 2, false)))}),
        "scl" => json!({"kind": "disc", "about": "TR-DOS files", "files": entries(files::trd_list(&files::scl(d).ok()?))}),
        "scr" if d.len() >= 6912 => json!({"kind": "screen", "about": "A screen", "screen": d[..6912].to_vec()}),
        "rom" => json!({"kind": "cartridge", "about": format!("A ROM of {}K", d.len() / 1024)}),
        "bas" => json!({"kind": "basic", "about": "BASIC", "text": String::from_utf8_lossy(d).chars().take(4000).collect::<String>()}),
        "asm" | "z80" => json!({"kind": "source", "about": "Z80 source", "text": String::from_utf8_lossy(d).chars().take(4000).collect::<String>()}),
        _ => return None,
    })
}

const VARIABLES: [(u16, &str); 67] = [
    (0x4000, "SCREEN"), (0x5800, "ATTRS"), (0x5C00, "KSTATE"), (0x5C08, "LAST_K"), (0x5C09, "REPDEL"), (0x5C0A, "REPPER"), (0x5C0B, "DEFADD"), (0x5C0D, "K_DATA"), (0x5C0E, "TVDATA"), (0x5C10, "STRMS"), (0x5C36, "CHARS"), (0x5C38, "RASP"), (0x5C39, "PIP"),
    (0x5C3A, "ERR_NR"), (0x5C3B, "FLAGS"), (0x5C3C, "TV_FLAG"), (0x5C3D, "ERR_SP"), (0x5C3F, "LIST_SP"), (0x5C41, "MODE"), (0x5C42, "NEWPPC"), (0x5C44, "NSPPC"), (0x5C45, "PPC"), (0x5C47, "SUBPPC"), (0x5C48, "BORDCR"), (0x5C49, "E_PPC"), (0x5C4B, "VARS"),
    (0x5C4D, "DEST"), (0x5C4F, "CHANS"), (0x5C51, "CURCHL"), (0x5C53, "PROG"), (0x5C55, "NXTLIN"), (0x5C57, "DATADD"), (0x5C59, "E_LINE"), (0x5C5B, "K_CUR"), (0x5C5D, "CH_ADD"), (0x5C5F, "X_PTR"), (0x5C61, "WORKSP"), (0x5C63, "STKBOT"), (0x5C65, "STKEND"),
    (0x5C67, "BREG"), (0x5C68, "MEM"), (0x5C6A, "FLAGS2"), (0x5C6B, "DF_SZ"), (0x5C6C, "S_TOP"), (0x5C6E, "OLDPPC"), (0x5C70, "OSPCC"), (0x5C71, "FLAGX"), (0x5C72, "STRLEN"), (0x5C74, "T_ADDR"), (0x5C76, "SEED"), (0x5C78, "FRAMES"), (0x5C7B, "UDG"),
    (0x5C7D, "COORDS"), (0x5C7F, "P_POSN"), (0x5C80, "PR_CC"), (0x5C82, "ECHO_E"), (0x5C84, "DF_CC"), (0x5C86, "DF_CCL"), (0x5C88, "S_POSN"), (0x5C8A, "SPOSNL"), (0x5C8C, "SCR_CT"), (0x5C8D, "ATTR_P"), (0x5C8F, "ATTR_T"), (0x5C91, "P_FLAG"), (0x5C92, "MEMBOT"), (0x5CB2, "RAMTOP"), (0x5CB4, "P_RAMT"),
];
const ROUTINES: [(u16, &str); 68] = [
    (0x0008, "ERROR_1"), (0x0010, "PRINT_A_1"), (0x0018, "GET_CHAR"), (0x0020, "NEXT_CHAR"), (0x0028, "FP_CALC"), (0x0030, "BC_SPACES"), (0x0038, "MASK_INT"), (0x0066, "NMI"), (0x028E, "KEY_SCAN"), (0x02BF, "KEYBOARD"), (0x03B5, "BEEPER"), (0x03F8, "BEEP"),
    (0x04C2, "SA_BYTES"), (0x0556, "LD_BYTES"), (0x0605, "SAVE_ETC"), (0x09F4, "PRINT_OUT"), (0x0C0A, "PO_MSG"), (0x0D6B, "CLS"), (0x0DAF, "CL_ALL"), (0x0DD9, "CL_SET"), (0x0DFE, "CL_SC_ALL"), (0x0E44, "CL_LINE"), (0x0EAC, "COPY"), (0x0ECD, "COPY_BUFF"), (0x0EF4, "COPY_LINE"),
    (0x0F2C, "EDITOR"), (0x10A8, "KEY_INPUT"), (0x11B7, "NEW"), (0x11CB, "START_NEW"), (0x12A2, "MAIN_EXEC"), (0x1303, "MAIN_4"), (0x155D, "MAIN_ADD"), (0x15D4, "WAIT_KEY"), (0x15F2, "PRINT_A_2"), (0x1601, "CHAN_OPEN"), (0x1615, "CHAN_FLAG"), (0x1655, "MAKE_ROOM"),
    (0x16B0, "SET_MIN"), (0x16C5, "SET_STK"), (0x1795, "AUTO_LIST"), (0x196E, "LINE_ADDR"), (0x1A1B, "OUT_NUM_1"), (0x1B17, "LINE_SCAN"), (0x1B28, "STMT_LOOP"), (0x1B8A, "LINE_RUN"), (0x1E94, "FIND_INT1"), (0x1E99, "FIND_INT2"), (0x1F05, "TEST_ROOM"), (0x1F54, "BREAK_KEY"),
    (0x1FCD, "PRINT"), (0x22AA, "PIXEL_ADD"), (0x22CB, "POINT_SUB"), (0x22DC, "PLOT"), (0x22E5, "PLOT_SUB"), (0x2320, "CIRCLE"), (0x2382, "DRAW"), (0x24B7, "DRAW_LINE"), (0x24FB, "SCANNING"), (0x28B2, "LOOK_VARS"), (0x2AFF, "LET"), (0x2BF1, "STK_FETCH"), (0x2C02, "DIM"),
    (0x2D28, "STACK_A"), (0x2D2B, "STACK_BC"), (0x2DA2, "FP_TO_BC"), (0x2DE3, "PRINT_FP"), (0x335B, "CALCULATE"), (0x3D00, "CHARSET"),
];
pub fn symbols(is_128: bool) -> Vec<(u32, String)> {
    let mut l: Vec<(u32, String)> = VARIABLES.iter().chain(&ROUTINES).map(|(a, n)| (*a as u32, n.to_string())).collect();
    if is_128 {
        l.extend([(0x5B5C, "BANKM".into()), (0x5B5F, "BAUD".into()), (0x5B67, "BANK678".into())]);
    }
    l
}
