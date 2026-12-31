import SinclairKit
import CCairo
import CGtk
import Foundation

/// The Print Centre's drawing, with Cairo, and its printing, with GTK. (The Mac's is in UI/PrintCentre.swift.)
extension PrintCentre {
    /// The dots as they are on the silver paper: burnt through to the black beneath, a little uneven.
    static func roll(_ dots: [UInt8]) -> CGImage? {
        let rows = dots.count / 32, k = 3, margin = 12
        guard rows > 0 else { return nil }
        let w = 256 * k + margin * 2 * k, h = (rows + 16) * k
        guard let s = cairo_image_surface_create(CAIRO_FORMAT_RGB24, Int32(w), Int32(h)), cairo_surface_status(s) == CAIRO_STATUS_SUCCESS else { return nil }
        defer { cairo_surface_destroy(s) }
        let c = cairo_create(s)!
        let silver = cairo_pattern_create_linear(0, 0, Double(w), 0)
        for (at, g) in [(0.0, 0.83), (0.35, 0.72), (0.6, 0.86), (1, 0.76)] { cairo_pattern_add_color_stop_rgb(silver, at, g, g, g) }
        cairo_set_source(c, silver)
        cairo_paint(c)
        cairo_pattern_destroy(silver)
        cairo_set_source_rgb(c, 0.13, 0.13, 0.15)
        for y in 0..<rows {
            for x in 0..<256 where dots[y * 32 + x / 8] & 0x80 >> (x & 7) != 0 {
                cairo_rectangle(c, Double((x + margin) * k), Double((y + 8) * k) + 0.2, Double(k) - ((x ^ y) & 1 == 0 ? 0 : 0.35), Double(k) - 0.4)
            }
            cairo_fill(c)
        }
        cairo_destroy(c)
        cairo_surface_flush(s)
        // (Cairo's are blue first.)
        let stride = Int(cairo_image_surface_get_stride(s)) / 4, from = UnsafeRawPointer(cairo_image_surface_get_data(s)!).assumingMemoryBound(to: UInt32.self)
        var px = [UInt32](repeating: 0, count: w * h)
        for y in 0..<h { for x in 0..<w { let p = from[y * stride + x]; px[y * w + x] = p & 0xFF00 | p >> 16 & 0xFF | (p & 0xFF) << 16 } }
        return CGImage(width: w, height: h, pixels: px)
    }

    var pdf: Data {
        guard showsRoll, let roll else { return pages.pdf(font: font, title: "Printed by MacSpectrum") }
        // As long as it is, and as wide as the paper was: four inches.
        let k = 288 / Double(roll.width), out = Paper(), held = Unmanaged.passRetained(out)
        defer { held.release() }
        let s = cairo_pdf_surface_create_for_stream({ to, bytes, n in
            guard let to, let bytes else { return CAIRO_STATUS_WRITE_ERROR }
            Unmanaged<Paper>.fromOpaque(to).takeUnretainedValue().data.append(bytes, count: Int(n))
            return CAIRO_STATUS_SUCCESS
        }, held.toOpaque(), 288, k * Double(roll.height))!
        cairo_pdf_surface_set_metadata(s, CAIRO_PDF_METADATA_TITLE, "ZX Printer")
        cairo_pdf_surface_set_metadata(s, CAIRO_PDF_METADATA_CREATOR, "MacSpectrum")
        let c = cairo_create(s)!
        cairo_scale(c, k, k)
        // (The picture has the surface, so it has to last as long as the page does.)
        let picture = PlatformImage(roll)
        cairo_set_source_surface(c, picture.cairoSurface, 0, 0)
        cairo_pattern_set_filter(cairo_get_source(c), CAIRO_FILTER_NEAREST)
        cairo_paint(c)
        cairo_show_page(c)
        cairo_destroy(c)
        cairo_surface_finish(s)
        cairo_surface_destroy(s)
        withExtendedLifetime(picture) {}
        return out.data
    }
    private final class Paper { var data = Data() }

    /// The desktop's own printing window (its portal, in a sandbox), with the PDF.
    func printOnPaper(over w: Window?) {
        let u = FileManager.default.temporaryDirectory.appendingPathComponent("MacSpectrum Printout \(getpid()).pdf")
        do { try pdf.write(to: u) } catch { return Ask.tell("It couldn’t be printed", error.localizedDescription) }
        let dialog = gtk_print_dialog_new()!, file = u.gFile
        defer { g_object_unref(gpointer(file)); g_object_unref(gpointer(dialog)) }
        gtk_print_dialog_set_title(dialog, "Print")
        gtk_print_dialog_print_file(dialog, w?.window, nil, file, nil, { source, result, _ in
            var error: UnsafeMutablePointer<GError>?
            // (Thinking better of it is an error too, but not one to mention.)
            guard gtk_print_dialog_print_file_finish(OpaquePointer(source), result, &error) == 0, let e = error else { return }
            defer { g_error_free(e) }
            if e.pointee.domain != gtk_dialog_error_quark() || e.pointee.code == Int32(GTK_DIALOG_ERROR_FAILED.rawValue) {
                let words = String(cString: e.pointee.message)
                MainActor.assumeIsolated { Ask.tell("It couldn’t be printed", words) }
            }
        }, nil)
    }
}
