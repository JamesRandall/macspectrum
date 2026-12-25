import AppKit
import SinclairKit
import PDFKit
import SwiftUI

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

    /// The dots as they are on the silver paper: burnt through to the black beneath, a little uneven.
    private static func roll(_ dots: [UInt8]) -> CGImage? {
        let rows = dots.count / 32, k = 3, margin = 12
        guard rows > 0 else { return nil }
        let w = 256 * k + margin * 2 * k, h = (rows + 16) * k
        guard let c = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return nil }
        let silver = [CGColor(gray: 0.83, alpha: 1), CGColor(gray: 0.72, alpha: 1), CGColor(gray: 0.86, alpha: 1), CGColor(gray: 0.76, alpha: 1)]
        c.drawLinearGradient(CGGradient(colorsSpace: nil, colors: silver as CFArray, locations: [0, 0.35, 0.6, 1])!, start: .zero, end: CGPoint(x: w, y: 0), options: [])
        c.setFillColor(CGColor(red: 0.13, green: 0.13, blue: 0.15, alpha: 1))
        for y in 0..<rows {
            for x in 0..<256 where dots[y * 32 + x / 8] & 0x80 >> (x & 7) != 0 {
                c.fill(CGRect(x: Double((x + margin) * k), y: Double((rows + 8 - y - 1) * k) + 0.2, width: Double(k) - ((x ^ y) & 1 == 0 ? 0 : 0.35), height: Double(k) - 0.4))
            }
        }
        return c.makeImage()
    }

    var pdf: Data {
        guard showsRoll, let roll else { return pages.pdf(font: font, title: "Printed by MacSpectrum") }
        // As long as it is, and as wide as the paper was: four inches.
        let d = NSMutableData()
        var box = CGRect(x: 0, y: 0, width: 288, height: 288 * Double(roll.height) / Double(roll.width))
        guard let to = CGDataConsumer(data: d as CFMutableData), let c = CGContext(consumer: to, mediaBox: &box, [kCGPDFContextTitle: "ZX Printer", kCGPDFContextCreator: "MacSpectrum"] as CFDictionary) else { return Data() }
        c.beginPDFPage(nil)
        c.interpolationQuality = .none
        c.draw(roll, in: box)
        c.endPDFPage()
        c.closePDF()
        return d as Data
    }
    func exportPDF() {
        let p = NSSavePanel()
        p.allowedContentTypes = [.pdf]
        p.nameFieldStringValue = "Printout.pdf"
        if p.runModal() == .OK, let u = p.url { do { try pdf.write(to: u) } catch { Fleet.shared.front.error = error.localizedDescription } }
    }
    func printOnMac() {
        guard let document = PDFDocument(data: pdf) else { return }
        let info = NSPrintInfo.shared
        info.paperSize = PrintSettings.Paper.a4 == settings.paper || showsRoll ? PrintSettings.Paper.a4.size : settings.paper.size
        (info.topMargin, info.bottomMargin, info.leftMargin, info.rightMargin) = (0, 0, 0, 0)
        document.printOperation(for: info, scalingMode: .pageScaleToFit, autoRotate: false)?.run()
    }
}

struct PrintCentreWindow: View {
    @State private var centre = PrintCentre.shared
    @State private var zoom = 1.0

    var body: some View {
        Group {
            if centre.isEmpty {
                ContentUnavailableView("Nothing Printed", systemImage: "printer", description: Text("In BASIC, LPRINT prints a line, LLIST the program and COPY the screen, if there’s a printer: see Machine ▸ Hardware. On a QL, it’s OPEN #5,SER1."))
            } else if centre.showsRoll {
                ScrollView {
                    if let roll = centre.roll {
                        Image(decorative: roll, scale: 1).resizable().interpolation(.high)
                            .frame(width: 420 * zoom, height: 420 * zoom * Double(roll.height) / Double(roll.width))
                            .shadow(color: .black.opacity(0.35), radius: 8, y: 3).padding(24).frame(maxWidth: .infinity)
                            .accessibilityElement().accessibilityLabel("The ZX Printer’s paper, \(centre.dots.count / 32) rows of dots")
                    }
                }
                .defaultScrollAnchor(.bottom)
                .background(Color(nsColor: .underPageBackgroundColor))
            } else {
                ScrollView([.vertical, .horizontal]) {
                    LazyVStack(spacing: 18) {
                        ForEach(0..<centre.pages.pageCount, id: \.self) { i in
                            PageView(printout: centre.pages, index: i, font: centre.font)
                                .frame(width: centre.settings.paper.size.width * zoom, height: centre.settings.paper.size.height * zoom)
                                .shadow(color: .black.opacity(0.25), radius: 6, y: 2)
                        }
                    }.padding(24)
                }
                .background(Color(nsColor: .underPageBackgroundColor))
            }
        }
        .frame(minWidth: 660, minHeight: 480)
        .navigationTitle("Print Centre")
        .navigationSubtitle(centre.isEmpty ? "" : centre.showsRoll ? "ZX Printer" : "\(centre.pages.pageCount) page\(centre.pages.pageCount == 1 ? "" : "s")")
        .toolbar {
            ToolbarItem(placement: .principal) {
                if !centre.bytes.isEmpty, !centre.dots.isEmpty { Picker("Show", selection: $centre.showsRoll) { Text("Paper").tag(false); Text("ZX Printer").tag(true) }.pickerStyle(.segmented) }
            }
            ToolbarItemGroup {
                Picker("Style", selection: $centre.settings.style) { ForEach(PrintSettings.Style.allCases, id: \.self) { Text($0.displayName).tag($0) } }.pickerStyle(.segmented).disabled(centre.showsRoll).help("Clean type, or dots as a dot-matrix printer makes them")
                Picker("Paper", selection: $centre.settings.paper) { ForEach(PrintSettings.Paper.allCases, id: \.self) { Text($0.displayName).tag($0) } }.disabled(centre.showsRoll).help("The paper it’s printed on")
                Slider(value: $zoom, in: 0.5...2) { Text("Zoom") }.frame(width: 110).help("Zoom")
            }
            ToolbarItemGroup {
                Button { centre.exportPDF() } label: { Label("Export PDF", systemImage: "square.and.arrow.up") }.help("Save it as a PDF")
                Button { centre.printOnMac() } label: { Label("Print", systemImage: "printer") }.help("Print it on the Mac’s printer")
                Button { centre.clear() } label: { Label("Clear", systemImage: "trash") }.help("Throw the paper away")
            }
        }
    }
}

/// One page, drawn by the same code as the PDF.
private struct PageView: View {
    let printout: Printout, index: Int, font: [UInt8]
    var body: some View {
        Canvas { context, size in
            context.withCGContext { cg in
                let paper = printout.settings.paper.size
                cg.scaleBy(x: size.width / paper.width, y: size.height / paper.height)
                // SwiftUI's canvas is top-down; the page is drawn bottom-up.
                cg.translateBy(x: 0, y: paper.height)
                cg.scaleBy(x: 1, y: -1)
                if index < printout.pageCount { printout.draw(page: index, in: cg, font: font) }
            }
        }
        .accessibilityElement()
        .accessibilityLabel("Page \(index + 1)")
        .accessibilityValue(index < printout.pageCount ? printout.text(page: index) : "")
    }
}
