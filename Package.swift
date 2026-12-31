// swift-tools-version: 6.2
import PackageDescription

// The core is Rust: scripts/build-core.sh makes build/lib/libsinclair.a first
// (scripts/build-app.sh does everything on a Mac, and
// scripts/install-linux.sh on Linux).
//
// It builds on macOS (SwiftUI, AppKit and Metal) and on Linux (GTK 4 and
// libadwaita, with OpenGL, SDL and GStreamer). The manifest is evaluated on
// the machine that builds, so `#if os(Linux)` picks which. docs/linux.md says
// how the code divides.

#if os(Linux)
/// The parts of the app that only the Mac has.
let macOnly = ["Info.plist", "Resources", "Audio", "Rendering", "UI",
               "Debugger/BasicView.swift", "Debugger/DebuggerWindow.swift", "Debugger/GraphicsView.swift",
               "Library/GameLibraryView.swift", "Network/NetworkStudioView.swift",
               "Services/Input.swift", "Services/Platform.swift", "Services/Screenshots.swift", "Services/SelfTest.swift", "Services/Updates.swift", "Services/VideoRecorder.swift"]
let kitDependencies: [Target.Dependency] = ["CSinclair", "CZlib", "CCairo"]
let macProducts: [Product] = []
let app = Target.executableTarget(
    name: "MacSpectrum", dependencies: ["SinclairKit", "SinclairAgent", "CGtk", "CSDL3", "CGStreamer"],
    path: "Apps/MacSpectrum", exclude: macOnly)
/// The system's libraries, through pkg-config (scripts/linux-deps.sh installs them).
let system: [Target] = [
    .systemLibrary(name: "CGtk", path: "Apps/System/CGtk", pkgConfig: "libadwaita-1 gtk4 epoxy"),
    .systemLibrary(name: "CSDL3", path: "Apps/System/CSDL3", pkgConfig: "sdl3"),
    .systemLibrary(name: "CGStreamer", path: "Apps/System/CGStreamer", pkgConfig: "gstreamer-1.0 gstreamer-app-1.0"),
    .systemLibrary(name: "CCairo", path: "Apps/System/CCairo", pkgConfig: "cairo-pdf"),
    .systemLibrary(name: "CZlib", path: "Apps/System/CZlib", pkgConfig: "zlib"),
]
#else
let kitDependencies: [Target.Dependency] = ["CSinclair"]
let macProducts: [Product] = [.executable(name: "MacSpectrumQuickLook", targets: ["MacSpectrumQuickLook"])]
let app = Target.executableTarget(
    name: "MacSpectrum",
    dependencies: ["SinclairKit", "SinclairAgent", .product(name: "Sparkle", package: "Sparkle")],
    path: "Apps/MacSpectrum",
    exclude: ["Info.plist", "Resources", "Linux"],
    // Sparkle.framework is embedded in Contents/Frameworks.
    linkerSettings: [.unsafeFlags(["-Xlinker", "-rpath", "-Xlinker", "@executable_path/../Frameworks"])]
)
let system: [Target] = [
    // An app extension, so the system starts it. scripts/build-app.sh puts it in the app.
    .executableTarget(
        name: "MacSpectrumQuickLook",
        dependencies: ["SinclairPreview"],
        path: "Tools/quicklook/Extension",
        swiftSettings: [.unsafeFlags(["-application-extension"])],
        linkerSettings: [.unsafeFlags(["-Xlinker", "-e", "-Xlinker", "_NSExtensionMain", "-Xlinker", "-application_extension"])]
    ),
]
#endif

let package = Package(
    name: "MacSpectrum",
    platforms: [.macOS(.v26)],
    products: [
        .executable(name: "macspectrum-mcp", targets: ["macspectrum-mcp"]),
        .executable(name: "MacSpectrum", targets: ["MacSpectrum"]),
    ] + macProducts,
    dependencies: [
        // (Resolved on Linux too, so that Package.resolved is the same on both, but not built there.)
        .package(url: "https://github.com/sparkle-project/Sparkle", from: "2.6.0"),
    ],
    targets: [
        .systemLibrary(name: "CSinclair", path: "ffi/include"),
        .target(name: "SinclairKit", dependencies: kitDependencies, path: "Apps/SinclairKit",
                linkerSettings: [.unsafeFlags(["-L\(Context.packageDirectory)/build/lib"])]),
        .target(name: "SinclairAgent", dependencies: ["SinclairKit"], path: "Tools/SinclairAgent"),
        .executableTarget(name: "macspectrum-mcp", dependencies: ["SinclairAgent"], path: "Tools/macspectrum-mcp"),
        app,
        // (Only the Mac has Quick Look, but what it shows is tested everywhere.)
        .target(name: "SinclairPreview", dependencies: ["SinclairKit"], path: "Tools/quicklook/Preview"),
        .testTarget(name: "SinclairAgentTests", dependencies: ["SinclairAgent", "SinclairPreview"], path: "Tests/SinclairAgentTests"),
    ] + system,
    swiftLanguageModes: [.v5]
)
