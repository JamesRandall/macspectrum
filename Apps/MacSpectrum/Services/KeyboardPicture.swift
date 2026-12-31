import SinclairKit
import Foundation

/// A key, and all it says.
struct KeyCap: Identifiable {
    /// The core's name for it.
    var key: String
    var main: String
    /// What it types first, in K mode: PRINT.
    var word = ""
    /// With SYMBOL SHIFT (or the ZX81's SHIFT), in red.
    var red = ""
    /// Above and below, in extended mode; or the ZX81's functions.
    var above = "", below = ""
    var width = 1.0
    var id: String { key + main }
}

enum KeyboardPicture {
    /// "q PLOT|<=|SIN|ASN": the key, its keyword, and what's with the shifts.
    private static func row(_ s: String) -> [KeyCap] {
        s.split(separator: "  ").map { k in
            let t = k.trimmingCharacters(in: .whitespaces)
            let i = t.firstIndex(of: " ") ?? t.endIndex
            let p = (i < t.endIndex ? String(t[t.index(after: i)...]) : "").components(separatedBy: "¦") + ["", "", ""]
            return KeyCap(key: String(t[..<i]), main: String(t[..<i]).uppercased(), word: p[0], red: p[1], above: p[2], below: p[3])
        }
    }

    static let spectrum: [[KeyCap]] = [
        row("1 EDIT¦!¦BLUE¦DEF FN  2 CAPS LOCK¦@¦RED¦FN  3 TRUE VIDEO¦#¦MAGENTA¦LINE  4 INV. VIDEO¦$¦GREEN¦OPEN #  5 ◀︎¦%¦CYAN¦CLOSE #  6 ▼¦&¦YELLOW¦MOVE  7 ▲¦'¦WHITE¦ERASE  8 ▶︎¦(¦¦POINT  9 GRAPHICS¦)¦¦CAT  0 DELETE¦_¦BLACK¦FORMAT"),
        row("q PLOT¦<=¦SIN¦ASN  w DRAW¦<>¦COS¦ACS  e REM¦>=¦TAN¦ATN  r RUN¦<¦INT¦VERIFY  t RAND¦>¦RND¦MERGE  y RETURN¦AND¦STR$¦[  u IF¦OR¦CHR$¦]  i INPUT¦AT¦CODE¦IN  o POKE¦;¦PEEK¦OUT  p PRINT¦\"¦TAB¦©"),
        row("a NEW¦STOP¦READ¦~  s SAVE¦NOT¦RESTORE¦|  d DIM¦STEP¦DATA¦\\  f FOR¦TO¦SGN¦{  g GO TO¦THEN¦ABS¦}  h GO SUB¦↑¦SQR¦CIRCLE  j LOAD¦-¦VAL¦VAL$  k LIST¦+¦LEN¦SCREEN$  l LET¦=¦USR¦ATTR") + [KeyCap(key: "enter", main: "ENTER")],
        [KeyCap(key: "caps shift", main: "CAPS SHIFT", width: 1.25)] + row("z COPY¦:¦LN¦BEEP  x CLEAR¦£¦EXP¦INK  c CONT¦?¦LPRINT¦PAPER  v CLS¦/¦LLIST¦FLASH  b BORDER¦*¦BIN¦BRIGHT  n NEXT¦,¦INKEY$¦OVER  m PAUSE¦.¦PI¦INVERSE") + [KeyCap(key: "symbol shift", main: "SYMBOL SHIFT", red: " "), KeyCap(key: "space", main: "BREAK SPACE", width: 1.5)],
    ]
    static let zx81: [[KeyCap]] = [
        row("1 ¦EDIT  2 ¦AND  3 ¦THEN  4 ¦TO  5 ¦◀︎  6 ¦▼  7 ¦▲  8 ¦▶︎  9 ¦GRAPHICS  0 ¦RUBOUT"),
        row("q PLOT¦\"\"¦¦SIN  w UNPLOT¦OR¦¦COS  e REM¦STEP¦¦TAN  r RUN¦<=¦¦INT  t RAND¦<>¦¦RND  y RETURN¦>=¦¦STR$  u IF¦$¦¦CHR$  i INPUT¦(¦¦CODE  o POKE¦)¦¦PEEK  p PRINT¦\"¦¦TAB"),
        row("a NEW¦STOP¦¦ARCSIN  s SAVE¦LPRINT¦¦ARCCOS  d DIM¦SLOW¦¦ARCTAN  f FOR¦FAST¦¦SGN  g GOTO¦LLIST¦¦ABS  h GOSUB¦**¦¦SQR  j LOAD¦-¦¦VAL  k LIST¦+¦¦LEN  l LET¦=¦¦USR") + [KeyCap(key: "enter", main: "NEW LINE", red: "FUNCTION")],
        [KeyCap(key: "shift", main: "SHIFT", red: " ")] + row("z COPY¦:¦¦LN  x CLEAR¦;¦¦EXP  c CONT¦?¦¦AT  v CLS¦/  b SCROLL¦*¦¦INKEY$  n NEXT¦<¦¦NOT  m PAUSE¦>¦¦π  . ¦,") + [KeyCap(key: "space", main: "SPACE", word: "BREAK", red: "£")],
    ]
    static let zx80: [[KeyCap]] = [
        row("1 ¦NOT  2 ¦AND  3 ¦THEN  4 ¦TO  5 ¦◀︎  6 ¦▼  7 ¦▲  8 ¦▶︎  9 ¦HOME  0 ¦RUBOUT"),
        row("q NEW  w LOAD  e SAVE  r RUN  t CONT  y REM¦\"  u IF¦$  i INPUT¦(  o PRINT¦)  p ¦*"),
        row("a LIST  s STOP  d DIM  f FOR  g GO TO  h POKE¦**  j RANDOMISE¦-  k LET¦+  l ¦=") + [KeyCap(key: "enter", main: "NEW LINE", red: "EDIT")],
        [KeyCap(key: "shift", main: "SHIFT", red: " ")] + row("z ¦:  x CLEAR¦;  c CLS¦?  v GO SUB¦/  b RETURN¦OR  n NEXT¦<  m ¦>  . ¦,") + [KeyCap(key: "space", main: "SPACE", word: "BREAK", red: "£")],
    ]
    static let ql: [[KeyCap]] = [
        row("f1  esc  1 ¦!  2 ¦@  3 ¦#  4 ¦$  5 ¦%  6 ¦^  7 ¦&  8 ¦*  9 ¦(  0 ¦)  - ¦_  = ¦+  £ ¦~  \\ ¦|"),
        [KeyCap(key: "f2", main: "F2"), KeyCap(key: "tab", main: "TAB", width: 1.5)] + row("q  w  e  r  t  y  u  i  o  p  [ ¦{  ] ¦}") + [KeyCap(key: "enter", main: "ENTER", width: 1.5)],
        [KeyCap(key: "f3", main: "F3"), KeyCap(key: "caps lock", main: "CAPS LOCK", width: 1.75)] + row("a  s  d  f  g  h  j  k  l  ; ¦:  ' ¦\"") + [KeyCap(key: "delete", main: "DELETE", width: 2.25)],
        [KeyCap(key: "f4", main: "F4"), KeyCap(key: "shift", main: "SHIFT", width: 2.25)] + row("z  x  c  v  b  n  m  , ¦<  . ¦>  / ¦?") + [KeyCap(key: "break", main: "BREAK", width: 2.75)],
        [KeyCap(key: "f5", main: "F5"), KeyCap(key: "control", main: "CTRL", width: 1.5), KeyCap(key: "left", main: "◀︎"), KeyCap(key: "right", main: "▶︎"), KeyCap(key: "space", main: "", width: 7), KeyCap(key: "up", main: "▲"), KeyCap(key: "down", main: "▼"), KeyCap(key: "alt", main: "ALT", width: 1.5)],
    ]
    static func rows(_ m: Model) -> [[KeyCap]] {
        switch m.family {
        case .ql: ql
        case .zx81: m.id == "zx80" ? zx80 : zx81
        case .spectrum: spectrum
        }
    }
}
