import SinclairKit
import SwiftUI

/// Every machine there is, and which is in front: the one the menus, the tool
/// windows, the controllers and the agents work.
@MainActor @Observable
final class Fleet {
    static let shared = Fleet()
    private(set) var machines: [Machine] = []
    private(set) var front: Machine
    /// Never switched on: what's in front when nothing is.
    @ObservationIgnored let idle = Machine(id: UUID())

    init() { front = idle }

    func machine(_ id: UUID) -> Machine? { machines.first { $0.id == id } }

    /// Switches one on, in a window of its own.
    @discardableResult
    func new(model: String? = nil) -> Machine {
        let m = Machine(id: UUID())
        if let model, let x = Model.named(model) { m.model = x; AppSettings.shared.model = model }
        machines.append(m)
        front = m
        m.switchOn()
        Windows.openMachine(m)
        return m
    }
    /// For a window that opened without one, as macOS can do.
    func adopt(_ id: UUID) -> Machine {
        if let m = machine(id) { return m }
        let m = Machine(id: id)
        machines.append(m)
        return m
    }
    func add(_ m: Machine) { machines.append(m) }
    func remove(_ m: Machine) {
        machines.removeAll { $0 === m }
        if front === m { bring(machines.last { $0.isOn } ?? idle) }
    }
    /// Switches one off, and closes its window.
    func close(_ m: Machine) {
        Windows.closeMachine(m)
        m.switchOff()
        remove(m)
    }
    func bring(_ m: Machine) {
        guard front !== m else { return }
        front = m
        InputCenter.shared.releaseKeys()
        m.debugger.changed(follow: true)
        for x in machines { x.applyVolume() }
    }
    /// The one in front, or a new one if there's none.
    var current: Machine { front.isOn ? front : new() }
    func show() { if front.isOn { Windows.openMachine(front) } else { new() } }
}

/// The app's windows, opened from anywhere.
@MainActor
enum Windows {
    enum ID: String, CaseIterable {
        case welcome, console, library, tape, drives, hardware, keyboard, printer, debugger, graphics, agentSetup = "mcp-setup", agentLog = "mcp-log", whatsNew = "whats-new", guide, network
    }
    private static var action: OpenWindowAction?
    private static var dismissal: DismissWindowAction?
    static func adopt(_ open: OpenWindowAction, _ dismiss: DismissWindowAction) {
        let first = action == nil
        (action, dismissal) = (open, dismiss)
        if first { Task { AppDelegate.ready() } }
    }
    static func open(_ id: ID) {
        // (Whatever machine there is, or a new one.)
        if id == .console { return Fleet.shared.show() }
        if id == .guide { return guide() }
        action?(id: id.rawValue)
        activate()
    }
    static func guide(_ page: String = "getting-started") {
        GuideWindow.wanted = page
        NotificationCenter.default.post(name: GuideWindow.turn, object: nil)
        action?(id: ID.guide.rawValue)
        activate()
    }
    static func openMachine(_ m: Machine) {
        action?(id: ID.console.rawValue, value: m.id)
        activate()
    }
    static func closeMachine(_ m: Machine) { dismissal?(id: ID.console.rawValue, value: m.id) }
    static func close(_ id: ID) { dismissal?(id: id.rawValue) }
    /// (A self-test doesn't get in the user's way.)
    private static func activate() { if !AppSettings.isSelfTest { NSApp.activate() } }
}
