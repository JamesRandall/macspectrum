import SinclairKit
import CGtk
import Foundation

/// The television: the picture, taking the keyboard and the mouse. (The Mac's is Rendering/ScreenView.swift.)
@MainActor
final class Television {
    let area = GLArea()
    let renderer = Renderer()
    private weak var machine: Machine?
    /// The keys that are down, by their hardware codes, and what's held with them.
    private var down: Set<UInt32> = [], modifiers: Modifiers = [], leftAlt = false
    private(set) var captured = false
    /// Where the pointer was put, when following it; and where it last was, when it's captured.
    private var followed: CGPoint?, last: CGPoint?
    private var left = CGPoint.zero

    init(_ m: Machine) {
        machine = m
        m.renderer = renderer
        (renderer.host, renderer.area) = (m.host, area)
        let (a, r) = (area, renderer)
        a.focusable(true).expand()
        a.keep(self)
        a.onRealize {
            a.makeCurrent()
            if let e = a.errorMessage { return NSLog("\(App.name): there’s no OpenGL: \(e)") }
            r.setUp()
        }
        a.onUnrealize { a.makeCurrent(); r.tearDown() }
        a.onRender { r.draw(width: Int(a.width * a.scale), height: Int(a.height * a.scale)); return true }
        // (It's switched off and on again without the window going.)
        a.onTick { [weak m] _ in if let m, r.host !== m.host { r.host = m.host }; if r.isBehind { a.queueRender() }; return true }
        a.track {
            let s = AppSettings.shared
            _ = (s.displayStyle, s.monitor)
            a.queueRender()
        }
        a.onMap { [weak m] in m?.renderer = r }
        listen()
        point()
    }

    // MARK: Keys

    private func listen() {
        let keys = KeyController()
        keys.onPressed { [weak self] value, code, state in self?.pressed(value, code, state) ?? false }
        keys.onReleased { [weak self] _, code, state in self?.released(code) }
        area.add(keys)
        let focus = FocusController()
        focus.onLeave { [weak self] in self?.letGo() }
        area.add(focus)
    }
    private func letGo() {
        (down, modifiers, leftAlt) = ([], [], false)
        release()
        InputCenter.shared.releaseKeys()
    }
    private static func flag(_ k: UInt16) -> Modifiers? {
        switch Int(k) {
        case kVK_Shift, kVK_RightShift: .shift
        case kVK_Control, kVK_RightControl: .control
        case kVK_RightOption: .option
        default: nil
        }
    }

    private func pressed(_ value: UInt32, _ code: UInt32, _ state: GdkModifierType) -> Bool {
        guard let k = PCKeys.macCode(code) else { return false }
        // The left-hand Alt, and Super, are the app's and the desktop's.
        if Int(k) == kVK_Option { leftAlt = true; if captured, modifiers.contains(.control) { release() }; return false }
        if [kVK_Command, kVK_RightCommand].contains(Int(k)) { return false }
        if let f = Self.flag(k) {
            down.insert(code)
            modifiers.insert(f)
            // (Ctrl and Alt together let the mouse go.)
            if captured, f == .control, leftAlt { release() }
            InputCenter.shared.flags(k, modifiers)
            return true
        }
        if Int(k) == kVK_CapsLock {
            guard down.insert(code).inserted else { return true }
            modifiers.formSymmetricDifference(.capsLock)
            InputCenter.shared.flags(k, modifiers)
            return true
        }
        if leftAlt || state.rawValue & GDK_SUPER_MASK.rawValue != 0 { return false }
        if let m = machine, let w = Windows.existing(m), w.isFullscreen, Int(k) == kVK_F11 { return false }
        if Commands.isDebuggers(k, shift: modifiers.contains(.shift)) { return false }
        let typed = Self.character(value)
        // What it'd be without Ctrl and AltGr.
        var plain: guint = 0
        gdk_display_translate_key(gdk_display_get_default(), code, GdkModifierType(rawValue: modifiers.contains(.shift) ? GDK_SHIFT_MASK.rawValue : 0), 0, &plain, nil, nil, nil)
        guard InputCenter.shared.keyDown(k, characters: typed, plain: Self.character(plain) ?? typed, modifiers: modifiers) else { return false }
        down.insert(code)
        return true
    }
    private func released(_ code: UInt32) {
        guard let k = PCKeys.macCode(code) else { return }
        if Int(k) == kVK_Option { leftAlt = false; return }
        guard down.remove(code) != nil else { return }
        if let f = Self.flag(k) {
            // (There may be another of them down still.)
            if !down.contains(where: { PCKeys.macCode($0).flatMap(Self.flag) == f }) { modifiers.remove(f) }
            InputCenter.shared.flags(k, modifiers)
        } else if Int(k) != kVK_CapsLock { InputCenter.shared.keyUp(k) }
    }
    private static func character(_ value: UInt32) -> String? {
        let u = gdk_keyval_to_unicode(value)
        return u > 0 ? UnicodeScalar(u).map { String(Character($0)) } : nil
    }

    // MARK: The mouse

    private var mode: MouseMode { AppSettings.shared.mouseMode }
    func capture() {
        guard !captured else { return }
        captured = true
        last = nil
        area.cursor("none")
        machine?.say("Ctrl and Alt together let the mouse go")
    }
    func release() {
        followed = nil
        guard captured else { return }
        captured = false
        area.cursor(nil)
    }

    private func point() {
        let clicks = ClickGesture(button: 0)
        clicks.onPressed { [weak self, weak clicks] _, _, _ in
            guard let self, let n = clicks?.currentButton else { return }
            area.grabFocus()
            if let machine { Fleet.shared.bring(machine) }
            if mode == .capture, !captured { if n == 1 { capture() }; return }
            if mode != .off, n == 1 || n == 3 { InputCenter.shared.button(n == 1 ? 0 : 1, true) }
        }
        clicks.onReleased { [weak clicks] _, _, _ in
            if let n = clicks?.currentButton, n == 1 || n == 3 { InputCenter.shared.button(n == 1 ? 0 : 1, false) }
        }
        area.add(clicks)
        area.keep(clicks)
        let motion = MotionController()
        motion.onMotion { [weak self] x, y in self?.moved(CGPoint(x: x, y: y)) }
        motion.onLeave { [weak self] in self?.followed = nil; self?.last = nil }
        area.add(motion)
    }

    /// The mouse in steps of about a Spectrum's pixel. Its Y goes down the screen; the core turns it over.
    private func moved(_ p: CGPoint) {
        guard let host = machine?.host, mode != .off else { return }
        if mode == .capture {
            // (GTK can't hold the pointer still, so it's followed while it's over the picture.)
            defer { last = p }
            guard captured, let last else { return }
            left.x += (p.x - last.x) / 1.5; left.y += (p.y - last.y) / 1.5
            return send(host)
        }
        // Following: the program draws its own pointer, which can't be seen from here, so
        // it's pushed into the corner as this one comes onto the picture, and brought out to it.
        let (w0, h0) = (Double(area.width), Double(area.height)), shape = host.published.picture.shape
        let h = min(h0, w0 / shape), w = h * shape
        let at = CGPoint(x: min(255, max(0, (p.x - w0 / 2) / w * 320 + 128)), y: min(191, max(0, (p.y - h0 / 2) / h * 240 + 96)))
        if followed == nil {
            host.moveMouse(-300, -300)
            followed = .zero
        }
        left = CGPoint(x: at.x - followed!.x, y: at.y - followed!.y)
        followed = CGPoint(x: followed!.x + left.x.rounded(.towardZero), y: followed!.y + left.y.rounded(.towardZero))
        send(host)
    }
    private func send(_ h: EmulatorHost) {
        let (x, y) = (Int(left.x), Int(left.y))
        left.x -= CGFloat(x); left.y -= CGFloat(y)
        h.moveMouse(x, y)
    }
}
