#if canImport(CoreGraphics)
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

extension CGImage {
    /// From the core's RGBA pixels.
    public static func pixels(_ px: [UInt32], width: Int, height: Int, alpha: Bool = false) -> CGImage? {
        guard px.count >= width * height, width > 0, height > 0,
              let provider = CGDataProvider(data: px.withUnsafeBytes { Data($0) } as CFData) else { return nil }
        let a: CGImageAlphaInfo = alpha ? .last : .noneSkipLast
        return CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4,
                       space: CGColorSpace(name: CGColorSpace.sRGB)!,
                       bitmapInfo: CGBitmapInfo(rawValue: a.rawValue | CGBitmapInfo.byteOrder32Big.rawValue),
                       provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent)
    }

    public var png: Data? {
        let d = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(d, UTType.png.identifier as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(dest, self, nil)
        return CGImageDestinationFinalize(dest) ? d as Data : nil
    }
}

extension Picture {
    public var image: CGImage? { CGImage.pixels(pixels, width: width, height: height) }

    /// At the television's shape, twice the size or so, with sharp pixels.
    public var television: CGImage? {
        guard let image else { return nil }
        let tall = max(1, Int((2 / aspect).rounded()))
        guard let c = CGContext(data: nil, width: width * 2, height: height * tall, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return nil }
        c.interpolationQuality = .none
        c.draw(image, in: CGRect(x: 0, y: 0, width: width * 2, height: height * tall))
        return c.makeImage()
    }
}
#endif
