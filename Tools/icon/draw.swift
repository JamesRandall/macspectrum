// Draws the app icon's layers:  swiftc Tools/icon/draw.swift -o build/draw-icon && build/draw-icon
// With a folder, it makes a whole icon there as an .iconset too, for when actool can’t.
// (Apps/MacSpectrum/Resources/AppIcon.icon/icon.json puts them together.)
import AppKit

let out = URL(fileURLWithPath: "Apps/MacSpectrum/Resources/AppIcon.icon/Assets")
let size = 1024.0
var layers: [String: CGImage] = [:]
func layer(_ name: String, _ draw: (CGContext) -> Void) {
    let c = CGContext(data: nil, width: Int(size), height: Int(size), bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    draw(c)
    layers[name] = c.makeImage()!
    try! NSBitmapImageRep(cgImage: c.makeImage()!).representation(using: .png, properties: [:])!.write(to: out.appendingPathComponent(name + ".png"))
}
func colour(_ r: Double, _ g: Double, _ b: Double, _ a: Double = 1) -> CGColor { CGColor(srgbRed: r, green: g, blue: b, alpha: a) }
func box(_ c: CGContext, _ x: Double, _ y: Double, _ w: Double, _ h: Double, _ r: Double, _ k: CGColor) {
    c.addPath(CGPath(roundedRect: CGRect(x: x, y: y, width: w, height: h), cornerWidth: r, cornerHeight: r, transform: nil))
    c.setFillColor(k); c.fillPath()
}
func gradient(_ c: CGContext, _ x: Double, _ y: Double, _ w: Double, _ h: Double, _ r: Double, _ top: CGColor, _ bottom: CGColor) {
    c.saveGState()
    c.addPath(CGPath(roundedRect: CGRect(x: x, y: y, width: w, height: h), cornerWidth: r, cornerHeight: r, transform: nil)); c.clip()
    c.drawLinearGradient(CGGradient(colorsSpace: nil, colors: [top, bottom] as CFArray, locations: nil)!, start: CGPoint(x: 0, y: y + h), end: CGPoint(x: 0, y: y), options: [])
    c.restoreGState()
}

// Four bands across the corner, in a Spectrum's colours, bright at the top.
layer("stripe") { c in
    let bands = [(0.9, 0.1, 0.13), (1.0, 0.84, 0.08), (0.1, 0.72, 0.27), (0.08, 0.68, 0.92)], w = 92.0
    for (i, k) in bands.enumerated() {
        let x = 560 + Double(i) * w
        c.saveGState()
        c.move(to: CGPoint(x: x, y: 0)); c.addLine(to: CGPoint(x: x + w, y: 0)); c.addLine(to: CGPoint(x: x + w + 420, y: size)); c.addLine(to: CGPoint(x: x + 420, y: size)); c.closePath()
        c.clip()
        c.drawLinearGradient(CGGradient(colorsSpace: nil, colors: [colour(k.0, k.1, k.2), colour(k.0 * 0.72, k.1 * 0.72, k.2 * 0.72)] as CFArray, locations: nil)!, start: CGPoint(x: 0, y: size), end: .zero, options: [])
        c.restoreGState()
    }
}

// One rubber key, with a cursor for its letter: K, inverse, in the machine's own sort of pixels.
layer("key") { c in
    box(c, 148, 236, 560, 540, 92, colour(0.27, 0.3, 0.34))
    gradient(c, 148, 262, 560, 526, 92, colour(0.72, 0.77, 0.82), colour(0.5, 0.55, 0.61))
    box(c, 268, 366, 320, 320, 10, colour(0.05, 0.05, 0.06))
    let p = 40.0
    for (y, row) in ["100010", "100100", "111000", "100100", "100010", "100001"].enumerated() { for (x, b) in row.enumerated() where b == "1" { box(c, 268 + Double(x + 1) * p, 366 + Double(6 - y) * p, p + 0.5, p + 0.5, 0, colour(0.96, 0.97, 0.98)) } }
}

if CommandLine.arguments.count > 1 {
    let set = URL(fileURLWithPath: CommandLine.arguments[1])
    try! FileManager.default.createDirectory(at: set, withIntermediateDirectories: true)
    for (points, scale) in [(16, 1), (16, 2), (32, 1), (32, 2), (128, 1), (128, 2), (256, 1), (256, 2), (512, 1), (512, 2)] {
        let n = points * scale
        let c = CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        c.interpolationQuality = .high
        c.scaleBy(x: Double(n) / size, y: Double(n) / size)
        // Apple's shape: 824 across, in the middle of 1024.
        let shape = CGPath(roundedRect: CGRect(x: 100, y: 100, width: 824, height: 824), cornerWidth: 186, cornerHeight: 186, transform: nil)
        c.saveGState()
        c.setShadow(offset: CGSize(width: 0, height: -10 * Double(n) / size), blur: 24 * Double(n) / size, color: colour(0, 0, 0, 0.35))
        c.addPath(shape); c.setFillColor(colour(0.08, 0.08, 0.09)); c.fillPath()
        c.restoreGState()
        c.saveGState()
        c.addPath(shape); c.clip()
        gradient(c, 100, 100, 824, 824, 0, colour(0.17, 0.17, 0.19), colour(0.04, 0.04, 0.05))
        c.setShadow(offset: CGSize(width: 0, height: -8 * Double(n) / size), blur: 20 * Double(n) / size, color: colour(0, 0, 0, 0.5))
        for l in ["stripe", "key"] { c.draw(layers[l]!, in: CGRect(x: 100, y: 100, width: 824, height: 824)) }
        c.restoreGState()
        try! NSBitmapImageRep(cgImage: c.makeImage()!).representation(using: .png, properties: [:])!
            .write(to: set.appendingPathComponent("icon_\(points)x\(points)\(scale == 2 ? "@2x" : "").png"))
    }
}
