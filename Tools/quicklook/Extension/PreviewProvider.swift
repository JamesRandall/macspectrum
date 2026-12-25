// The Quick Look preview: an app extension, in MacSpectrum.app's PlugIns.
// Its entry point is NSExtensionMain (see Package.swift), which makes one of these.
import Foundation
import QuickLookUI
import SinclairPreview
import UniformTypeIdentifiers

@objc(MacSpectrumPreviewProvider)
final class PreviewProvider: QLPreviewProvider, QLPreviewingController {
    func providePreview(for request: QLFilePreviewRequest) async throws -> QLPreviewReply {
        let html = FilePreview.html(request.fileURL)
        return QLPreviewReply(dataOfContentType: .html, contentSize: CGSize(width: 640, height: 640)) { _ in Data(html.utf8) }
    }
}
