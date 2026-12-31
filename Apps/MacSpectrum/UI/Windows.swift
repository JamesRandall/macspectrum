import SwiftUI

extension Windows {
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
