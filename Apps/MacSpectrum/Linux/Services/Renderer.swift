import SinclairKit
import CGtk
import Foundation

/// Draws a computer's picture with OpenGL, letterboxed at the television's shape: the Mac's Metal, line for line.
@MainActor
final class Renderer {
    private var program: GLuint = 0, vertices: GLuint = 0, texture: GLuint = 0
    private var size = (width: 0, height: 0), shape = 4 / 3.0
    private var uniforms: [String: GLint] = [:]
    private var shown: UInt64 = .max, shownAt: UInt64 = .max
    private weak var showing: EmulatorHost?
    weak var host: EmulatorHost?
    /// What it draws in: there's one for each window.
    weak var area: GLArea?
    private(set) var failure: String?

    static func place(shown a: Double, in s: CGSize) -> CGRect {
        var w = s.width, h = s.width / a
        if h > s.height { h = s.height; w = h * a }
        return CGRect(x: (s.width - w) / 2, y: (s.height - h) / 2, width: w, height: h)
    }

    // (All of it's done with the area's context current.)
    func setUp() {
        let header = linux_gl_is_es() != 0 ? "#version 300 es\nprecision highp float;\nprecision highp int;\n" : "#version 150\n"
        guard let v = compile(GLenum(GL_VERTEX_SHADER), header + Self.vertexShader), let f = compile(GLenum(GL_FRAGMENT_SHADER), header + Self.fragmentShader) else { return }
        program = linux_gl_create_program()
        linux_gl_attach_shader(program, v)
        linux_gl_attach_shader(program, f)
        linux_gl_link_program(program)
        linux_gl_delete_shader(v)
        linux_gl_delete_shader(f)
        guard linux_gl_program_ok(program) != 0 else { return fail { linux_gl_program_log(program, $0, $1) } }
        vertices = linux_gl_gen_vertex_array()
        texture = linux_gl_gen_texture()
        linux_gl_bind_texture(0, texture)
        linux_gl_texture_parameters()
        (size, showing) = ((0, 0), nil)
    }
    func tearDown() {
        if program != 0 { linux_gl_delete_program(program) }
        if texture != 0 { linux_gl_delete_texture(texture) }
        if vertices != 0 { linux_gl_delete_vertex_array(vertices) }
        (program, texture, vertices) = (0, 0, 0)
    }
    private func compile(_ type: GLenum, _ source: String) -> GLuint? {
        let s = linux_gl_create_shader(type)
        linux_gl_shader_source(s, source)
        linux_gl_compile_shader(s)
        guard linux_gl_shader_ok(s) != 0 else { fail { linux_gl_shader_log(s, $0, $1) }; linux_gl_delete_shader(s); return nil }
        return s
    }
    private func fail(_ log: (UnsafeMutablePointer<CChar>, GLsizei) -> Void) {
        var b = [CChar](repeating: 0, count: 4096)
        b.withUnsafeMutableBufferPointer { log($0.baseAddress!, GLsizei($0.count)) }
        failure = String(cString: b)
        NSLog("\(App.name): OpenGL: \(failure!)")
    }

    /// Whether there's something it hasn't drawn.
    var isBehind: Bool {
        host !== showing || host.map { let p = $0.published; return p.picture.number != shown || p.now != shownAt } ?? false
    }
    private func set(_ n: String, _ v: Int) { linux_gl_uniform1i(at(n), GLint(v)) }
    private func set(_ n: String, _ v: Double) { linux_gl_uniform1f(at(n), GLfloat(v)) }
    private func at(_ n: String) -> GLint {
        if let l = uniforms[n] { return l }
        let l = linux_gl_uniform_location(program, n)
        uniforms[n] = l
        return l
    }

    func draw(width: Int, height: Int) {
        linux_gl_viewport(0, 0, GLsizei(width), GLsizei(height))
        linux_gl_clear(0, 0, 0)
        let new = host !== showing
        showing = host
        guard program != 0, let p = host?.published else { return }
        linux_gl_bind_texture(0, texture)
        if new || p.picture.number != shown || p.now != shownAt {
            let f = p.picture
            (shown, shownAt, shape) = (f.number, p.now, f.shape)
            // (Each model's picture has its own size.)
            if f.width > 0, f.height > 0, f.pixels.count >= f.width * f.height { f.pixels.withUnsafeBytes { b in
                if size == (f.width, f.height) { linux_gl_texture_subimage(GLsizei(f.width), GLsizei(f.height), b.baseAddress) } else {
                    linux_gl_texture_image(GLsizei(f.width), GLsizei(f.height), b.baseAddress)
                    size = (f.width, f.height)
                }
            } }
        }
        guard size.height > 0 else { return }
        let r = Self.place(shown: shape, in: CGSize(width: width, height: height))
        linux_gl_viewport(GLint(r.minX.rounded()), GLint(r.minY.rounded()), GLsizei(r.width.rounded()), GLsizei(r.height.rounded()))
        linux_gl_use_program(program)
        set("t", 0)
        settings(height: r.height)
        linux_gl_bind_vertex_array(vertices)
        linux_gl_draw_quad()
        linux_gl_bind_vertex_array(0)
        linux_gl_use_program(0)
    }

    /// What the shader's told, besides the picture.
    private func settings(height: Double) {
        let s = AppSettings.shared, (r, g, b) = s.monitor.tint
        let style = switch s.displayStyle { case .sharp: 0; case .smooth: 1; case .crt: 2 }
        set("style", style)
        set("viewportHeight", height)
        set("lines", Double(size.height))
        set("mono", s.monitor == .colour ? 0 : 1)
        set("red", Double(r)); set("green", Double(g)); set("blue", Double(b))
    }

    /// The picture as the window would show it.
    func image(width: Int, height: Int) -> CGImage? {
        guard program != 0 else { return nil }
        area?.makeCurrent()
        let old = linux_gl_framebuffer_binding()
        var target: GLuint = 0
        let f = linux_gl_offscreen(GLsizei(width), GLsizei(height), &target)
        defer { linux_gl_delete_offscreen(f, target, old) }
        draw(width: width, height: height)
        var px = [UInt32](repeating: 0, count: width * height)
        px.withUnsafeMutableBytes { linux_gl_read_pixels(0, 0, GLsizei(width), GLsizei(height), $0.baseAddress) }
        // (From the bottom up.)
        return CGImage(width: width, height: height, pixels: (0..<height).reversed().flatMap { px[$0 * width..<($0 + 1) * width] })
    }

    private static let vertexShader = """
    out vec2 uv;
    void main() {
        vec2 c = vec2((gl_VertexID & 1) == 0 ? -1.0 : 1.0, gl_VertexID < 2 ? -1.0 : 1.0);
        gl_Position = vec4(c, 0.0, 1.0);
        uv = vec2((c.x + 1.0) * 0.5, (1.0 - c.y) * 0.5);
    }
    """

    private static let fragmentShader = """
    in vec2 uv;
    out vec4 result;
    uniform sampler2D t;
    uniform int style, mono;
    uniform float viewportHeight, lines, red, green, blue;

    // Whole pixels, with only their edges blended: no shimmer at odd sizes.
    vec2 crisp(vec2 at, vec2 size) {
        vec2 p = at * size, seam = floor(p + 0.5), w = fwidth(p);
        return (seam + clamp((p - seam) / w, -0.5, 0.5)) / size;
    }
    // A raster line's colour in linear light, spread a little like a real spot.
    vec3 rasterLine(float x, float line) {
        float y = (clamp(line, 0.0, lines - 1.0) + 0.5) / lines, dx = 0.55 / float(textureSize(t, 0).x);
        vec3 c = texture(t, vec2(x, y)).rgb * 0.5 + texture(t, vec2(x - dx, y)).rgb * 0.25 + texture(t, vec2(x + dx, y)).rgb * 0.25;
        return pow(c, vec3(2.2));
    }
    // The beam across the line; bright lines are wider.
    vec3 spot(vec3 c, float d) {
        vec3 w = mix(vec3(0.24), vec3(0.36), sqrt(c));
        return c * exp(-0.5 * d * d / (w * w));
    }
    // One phosphor: colours are shades by their brightness.
    vec4 shown(vec3 c) {
        if (mono != 0) { c = pow(dot(pow(c, vec3(2.2)), vec3(0.299, 0.587, 0.114)), 1.0 / 2.2) * vec3(red, green, blue); }
        return vec4(c, 1.0);
    }

    void main() {
        vec2 size = vec2(textureSize(t, 0));
        // (Sampled whatever the style is, as fwidth has to be worked out for every dot.)
        vec2 edges = crisp(uv, size);
        if (style == 0) { result = shown(texture(t, edges).rgb); return; }
        if (style == 1) { result = shown(texture(t, uv).rgb); return; }
        float perLine = viewportHeight / lines, strength = clamp((perLine - 1.5) / 1.5, 0.0, 1.0);
        float y = uv.y * lines, line = floor(y), off = y - line - 0.5;
        vec3 a = rasterLine(uv.x, line), b = rasterLine(uv.x, off < 0.0 ? line - 1.0 : line + 1.0);
        vec3 scanned = (spot(a, off) + spot(b, 1.0 - abs(off))) * 1.25;
        vec3 c = mix(mix(a, b, abs(off) * 0.5), scanned, strength);
        if (perLine >= 3.0 && mono == 0) {
            int stripe = int(gl_FragCoord.x) % 3;
            c *= vec3(stripe == 0 ? 1.0 : 0.88, stripe == 1 ? 1.0 : 0.88, stripe == 2 ? 1.0 : 0.88) * 1.08;
        }
        vec2 d = uv - 0.5;
        c *= 1.0 - dot(d, d) * 0.22;
        result = shown(pow(clamp(c, 0.0, 1.0), vec3(1.0 / 2.2)));
    }
    """
}
