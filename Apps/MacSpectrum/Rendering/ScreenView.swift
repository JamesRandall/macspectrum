import MetalKit
import SwiftUI
import UniformTypeIdentifiers

/// The television: the Metal view, taking the keyboard, the mouse and dropped files.
struct ScreenView: NSViewRepresentable {
    let machine: Machine

    func makeNSView(context: Context) -> ScreenMTKView {
        let v = ScreenMTKView(frame: .zero, device: MTLCreateSystemDefaultDevice())
        v.colorPixelFormat = .bgra8Unorm
        v.clearColor = MTLClearColor(red: 0, green: 0, blue: 0, alpha: 1)
        v.preferredFramesPerSecond = 120
        if let d = v.device, let r = Renderer(device: d, format: v.colorPixelFormat) {
            v.renderer = r
            v.delegate = r
        }
        v.machine = machine
        v.registerForDraggedTypes([.fileURL])
        return v
    }
    func updateNSView(_ v: ScreenMTKView, context: Context) {
        v.machine = machine
        v.renderer?.host = machine.host
    }
    static func dismantleNSView(_ v: ScreenMTKView, coordinator: ()) { v.release() }
}

final class ScreenMTKView: MTKView {
    var renderer: Renderer?
    weak var machine: Machine? { didSet { machine?.renderer = renderer; renderer?.host = machine?.host } }
    private(set) var captured = false
    /// Where the pointer was put, when following it.
    private var followed: CGPoint?
    private var left = CGPoint.zero

    override var acceptsFirstResponder: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        window?.makeFirstResponder(self)
        window?.acceptsMouseMovedEvents = true
        guard let window else { return }
        NotificationCenter.default.addObserver(self, selector: #selector(resigned), name: NSWindow.didResignKeyNotification, object: window)
        NotificationCenter.default.addObserver(self, selector: #selector(became), name: NSWindow.didBecomeKeyNotification, object: window)
        updateTrackingAreas()
        if window.isKeyWindow { became() }
    }
    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        for a in trackingAreas { removeTrackingArea(a) }
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect], owner: self))
    }
    @objc private func became() { if let machine { Fleet.shared.bring(machine) } }
    @objc private func resigned() { release(); InputCenter.shared.releaseKeys() }
    override func resignFirstResponder() -> Bool { release(); InputCenter.shared.releaseKeys(); return true }

    // MARK: Keys

    override func keyDown(with e: NSEvent) {
        if e.modifierFlags.contains(.command) { return super.keyDown(with: e) }
        if !InputCenter.shared.keyDown(e.keyCode, characters: e.characters, plain: e.charactersIgnoringModifiers, modifiers: e.modifierFlags), !e.isARepeat { super.keyDown(with: e) }
    }
    override func keyUp(with e: NSEvent) { InputCenter.shared.keyUp(e.keyCode) }
    override func flagsChanged(with e: NSEvent) {
        // (Control and Option together let the mouse go.)
        if captured, e.modifierFlags.isSuperset(of: [.control, .option]) { release() }
        InputCenter.shared.flags(e.keyCode, e.modifierFlags)
    }
    // (Edit ▸ Copy and Paste.)
    @objc func copy(_ sender: Any?) { machine?.copyText() }
    @objc func paste(_ sender: Any?) { machine?.paste() }

    // MARK: The mouse

    private var mode: MouseMode { AppSettings.shared.mouseMode }
    func capture() {
        guard !captured else { return }
        captured = true
        CGAssociateMouseAndMouseCursorPosition(0)
        NSCursor.hide()
        machine?.say("Control and Option together let the mouse go")
    }
    func release() {
        followed = nil
        guard captured else { return }
        captured = false
        CGAssociateMouseAndMouseCursorPosition(1)
        NSCursor.unhide()
    }
    override func mouseDown(with e: NSEvent) {
        window?.makeFirstResponder(self)
        if let machine { Fleet.shared.bring(machine) }
        if mode == .capture, !captured { return capture() }
        if mode != .off { InputCenter.shared.button(0, true) }
    }
    override func mouseUp(with e: NSEvent) { InputCenter.shared.button(0, false) }
    override func rightMouseDown(with e: NSEvent) { if mode == .off { super.rightMouseDown(with: e) } else { InputCenter.shared.button(1, true) } }
    override func rightMouseUp(with e: NSEvent) { InputCenter.shared.button(1, false) }
    override func mouseMoved(with e: NSEvent) { moved(e) }
    override func mouseDragged(with e: NSEvent) { moved(e) }
    override func rightMouseDragged(with e: NSEvent) { moved(e) }
    override func mouseExited(with e: NSEvent) { followed = nil }

    /// The mouse in steps of about a Spectrum's pixel. Its Y goes down the screen; the core turns it over.
    private func moved(_ e: NSEvent) {
        guard let host = machine?.host, mode != .off else { return }
        if mode == .capture {
            guard captured else { return }
            left.x += e.deltaX / 1.5; left.y += e.deltaY / 1.5
            send(host)
            return
        }
        // Following: the program draws its own pointer, which can't be seen from here, so
        // it's pushed into the corner as the Mac's comes onto the picture, and brought out to it.
        let p = convert(e.locationInWindow, from: nil), shape = host.published.picture.shape
        let h = min(bounds.height, bounds.width / shape), w = h * shape
        let at = CGPoint(x: min(255, max(0, ((p.x - bounds.midX) / w * 320) + 128)), y: min(191, max(0, (isFlipped ? p.y - bounds.midY : bounds.midY - p.y) / h * 240 + 96)))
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

    // MARK: Files

    private func dropped(_ i: NSDraggingInfo) -> URL? {
        (i.draggingPasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL])?.first
    }
    override func draggingEntered(_ i: NSDraggingInfo) -> NSDragOperation { dropped(i).map(Machine.canOpen) == true ? .copy : [] }
    override func performDragOperation(_ i: NSDraggingInfo) -> Bool {
        guard let u = dropped(i) else { return false }
        machine?.open(u)
        return true
    }
}
