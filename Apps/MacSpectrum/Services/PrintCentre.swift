#if canImport(CoreGraphics)
import CoreGraphics
#endif
import Foundation
import Observation
import SinclairKit

/// Everything that's been printed: characters on paper, and a ZX Printer's dots on its silver roll.
@MainActor @Observable
final class PrintCentre {
    static let shared = PrintCentre()
    private(set) var bytes: [UInt8] = []
    private(set) var pages = Printout([])
    /// The ZX Printer's rows, 32 bytes each.
    private(set) var dots: [UInt8] = []
    private(set) var roll: CGImage?
    var showsRoll = false
    var settings = PrintSettings() { didSet { lay() } }
    @ObservationIgnored private var laying = false
    /// The Spectrum's own characters.
    @ObservationIgnored let font: [UInt8] = {
        guard let u = AppSettings.resource("roms/48.rom"), let d = try? Data(contentsOf: u), d.count >= 0x4000 else { return [] }
        return Array(d[0x3D00..<0x4000])
    }()
    var isEmpty: Bool { bytes.isEmpty && dots.isEmpty }

    func print(_ b: [UInt8], dots d: [UInt8] = []) {
        if isEmpty || b.isEmpty || d.isEmpty { showsRoll = b.isEmpty }
        bytes += b
        dots += d
        dots.removeFirst(max(0, dots.count - 32 * 20_000))
        bytes.removeFirst(max(0, bytes.count - 4_000_000))
        guard !laying else { return }
        laying = true
        Task { try? await Task.sleep(for: .milliseconds(120)); laying = false; lay() }
    }
    private func lay() {
        pages = Printout(bytes, settings: settings)
        roll = Self.roll(dots)
    }
    func clear() { (bytes, dots) = ([], []); lay() }

    func exportPDF() {
        Platform.save(as: "Printout.pdf", types: ["pdf"]) { [self] u in
            do { try pdf.write(to: u) } catch { Fleet.shared.front.error = error.localizedDescription }
        }
    }
}
