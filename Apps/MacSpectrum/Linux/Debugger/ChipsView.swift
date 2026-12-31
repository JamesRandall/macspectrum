import SinclairKit
import CGtk
import Foundation

/// Every device's state, as the core has it: a group for each.
@MainActor
enum ChipsView {
    static func make(_ d: DebuggerModel) -> Widget {
        let facts = FactsView()
        let buttons = (0..<4).map { n in ToggleButton(["A", "B", "C", "Beeper"][n]) { _ in } }
        let muted = { d.hardware["mutedChannels"] as? Int ?? (d.hardware["sound"] as? JSON)?["mutedChannels"] as? Int ?? 0 }
        for (n, b) in buttons.enumerated() { b.onClicked { if b.isOn != (muted() >> n & 1 == 0) { d.run("options", ["mutedChannels": muted() ^ 1 << n]) } } }
        let listen = Box(.vertical, spacing: 6) { Label("Listen To", style: "heading").xalign(0); Box(.horizontal, spacing: 6) { buttons } }
        let box = Box(.vertical, spacing: 16) { facts.box; listen }.margin(14)
        box.track {
            _ = d.hardwareNumber
            let h = d.hardware
            let loose = h.keys.sorted().filter { !(h[$0] is JSON) && !(h[$0] is [Any]) && $0 != "mutedChannels" }
            facts.show([loose.isEmpty ? nil : Facts("The Machine", loose.map { (words($0), text(h[$0])) })]
                + h.keys.sorted().filter { h[$0] is JSON }.map { k in
                    let v = h[k] as? JSON ?? [:]
                    return Facts(words(k), v.keys.sorted().flatMap { n in (v[n] as? [JSON]).map { list(n, $0) } ?? [(words(n), text(v[n]))] })
                }
                + h.keys.sorted().filter { h[$0] is [Any] }.map { k in Facts(words(k), (h[k] as? [JSON]).map { list(k, $0) } ?? [("", text(h[k]))]) })
            listen.isVisible = !d.isQL
            for (n, b) in buttons.enumerated() { b.isOn = muted() >> n & 1 == 0 }
        }
        box.onMap { d.wantsHardware = true; d.refresh() }
        box.onUnmap { d.wantsHardware = false }
        return ScrolledWindow(box, horizontal: GTK_POLICY_NEVER)
    }

    private static func list(_ name: String, _ l: [JSON]) -> [(String, String)] {
        l.enumerated().map { i, v in
            (v["name"] as? String ?? "\(words(name)) \(i)", v.keys.sorted().filter { $0 != "name" }.map { "\(words($0).lowercased()) \(text(v[$0]))" }.joined(separator: ", "))
        }
    }
    /// "interruptWaiting" is "Interrupt waiting".
    static func words(_ s: String) -> String {
        if s == s.uppercased() || s.count <= 3 { return s.uppercased() }
        let w = s.replacingOccurrences(of: "([a-z0-9])([A-Z])", with: "$1 $2", options: .regularExpression)
        return w.prefix(1).uppercased() + w.dropFirst().lowercased()
    }
    static func text(_ v: Any?) -> String {
        switch v {
        case let b as NSNumber where CFGetTypeID(b) == CFBooleanGetTypeID(): b.boolValue ? "yes" : "no"
        case let n as Int: n > 255 ? "\(n) ($\(hex4(UInt32(truncatingIfNeeded: n))))" : "\(n)"
        case let n as Double: n.formatted(.number.precision(.fractionLength(0...2)))
        case let s as String: s
        case let l as [Any]: l.map { text($0) }.joined(separator: " ")
        case let j as JSON: j.keys.sorted().map { "\(words($0).lowercased()) \(text(j[$0]))" }.joined(separator: ", ")
        default: "—"
        }
    }
}
