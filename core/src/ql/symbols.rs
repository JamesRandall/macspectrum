//! Names for the QL's hardware, the system's variables and the ROM's vectors.

pub const REGISTERS: [(u32, &str, &str); 12] = [
    (0x18000, "PC_CLOCK", "the clock"), (0x18002, "PC_TCTRL", "transmit control"), (0x18003, "PC_IPCWR", "the link to the 8049"),
    (0x18020, "PC_MCTRL", "Microdrive control and status"), (0x18021, "PC_INTR", "interrupts"), (0x18022, "PC_TDATA", "transmit data, and Microdrive track 1"), (0x18023, "PC_TRAK2", "Microdrive track 2"),
    (0x18063, "MC_STAT", "the ZX8301’s display control"), (0x20000, "SCREEN", "the screen"), (0x28000, "SYSVARS", "system variables, or the second screen"),
    (0x0C000, "CARTRIDGE", "the ROM cartridge"), (0x18001, "PC_CLOCK_SET", "the clock, a byte at a time"),
];

pub const VARIABLES: [(u32, &str); 62] = [
    (0x04, "SV_CHEAP"), (0x08, "SV_CHPFR"), (0x0C, "SV_FREE"), (0x10, "SV_BASIC"), (0x14, "SV_TRNSP"), (0x18, "SV_TRNFR"), (0x1C, "SV_RESPR"), (0x20, "SV_RAMT"), (0x2E, "SV_RAND"), (0x30, "SV_POLLM"),
    (0x32, "SV_TVMOD"), (0x33, "SV_SCRST"), (0x34, "SV_MCSTA"), (0x35, "SV_PCINT"), (0x37, "SV_NETNR"), (0x38, "SV_I2LST"), (0x3C, "SV_PLIST"), (0x40, "SV_SHLST"), (0x44, "SV_DRLST"), (0x48, "SV_DDLST"),
    (0x4C, "SV_KEYQ"), (0x50, "SV_TRAPV"), (0x54, "SV_BTPNT"), (0x58, "SV_BTBAS"), (0x5C, "SV_BTTOP"), (0x60, "SV_JBTAG"), (0x62, "SV_JBMAX"), (0x64, "SV_JBPNT"), (0x68, "SV_JBBAS"), (0x6C, "SV_JBTOP"),
    (0x70, "SV_CHTAG"), (0x72, "SV_CHMAX"), (0x74, "SV_CHPNT"), (0x78, "SV_CHBAS"), (0x7C, "SV_CHTOP"), (0x88, "SV_CAPS"), (0x8A, "SV_ARBUF"), (0x8C, "SV_ARDEL"), (0x8E, "SV_ARFRQ"), (0x90, "SV_ARCNT"),
    (0x92, "SV_CQCH"), (0x94, "SV_WP"), (0x96, "SV_SOUND"), (0x98, "SV_SER1C"), (0x9C, "SV_SER2C"), (0xA0, "SV_TMODE"), (0xA2, "SV_CSUB"), (0xA6, "SV_TIMO"), (0xA8, "SV_TIMOV"), (0xAA, "SV_FSTAT"),
    (0xAC, "SV_PROGD"), (0xB0, "SV_DATAD"), (0xB4, "SV_DESTD"), (0xEE, "SV_MDRUN"), (0xEF, "SV_MDCNT"), (0xF0, "SV_MDDID"), (0xF8, "SV_MDSTA"), (0x100, "SV_FSDEF"), (0x140, "SV_FSLST"), (0x144, "SV_TRAN"),
    (0x146, "SV_TRTAB"), (0x14A, "SV_MGTAB"),
];

/// The vectors, a word each from $C0: each is where the routine is.
const FIRST: &str = "MM.ALCHP MM.RECHP UT.WINDW UT.CON UT.SCR UT.ERR0 UT.ERR UT.MINT UT.MTEXT UT.LINK UT.UNLNK - MM.ALLOC MM.LNKFR IO.QSET IO.QTEST IO.QIN IO.QOUT IO.QEOF UT.CSTR IO.SERQ IO.SERIO CN.DATE CN.DAY CN.FTOD CN.ITOD CN.ITOBB CN.ITOBW CN.ITOBL CN.ITOHB CN.ITOHW CN.ITOHL CN.DTOF CN.DTOI CN.BTOIB CN.BTOIW CN.BTOIL CN.HTOIB CN.HTOIW CN.HTOIL BP.INIT CA.GTINT CA.GTFP CA.GTSTR CA.GTLIN BV.CHRIX RI.EXEC RI.EXECB BP.LET IO.NAME";
/// And from $124, which are $4000 further on than they say.
const SECOND: &str = "MD.READ MD.WRITE MD.VERIN MD.SECTR";

/// Every vector's name, where it is and where it goes.
pub fn vectors(word: &dyn Fn(u32) -> u16) -> Vec<(String, u32)> {
    let mut out = vec![];
    for (list, from, plus) in [(FIRST, 0xC0, 0), (SECOND, 0x124, 0x4000)] {
        for (i, n) in list.split(' ').enumerate().filter(|(_, n)| *n != "-") {
            let to = word(from + 2 * i as u32) as u32 + plus;
            out.push((n.to_string(), to));
        }
    }
    out
}
