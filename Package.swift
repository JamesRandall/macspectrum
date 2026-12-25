// swift-tools-version: 6.2
import PackageDescription

// The core is Rust: scripts/build-core.sh makes build/lib/libsinclair.a first
// (scripts/build-app.sh does everything).
let package = Package(
    name: "MacSpectrum",
    platforms: [.macOS(.v26)],
    products: [
        .executable(name: "macspectrum-mcp", targets: ["macspectrum-mcp"]),
        .executable(name: "MacSpectrum", targets: ["MacSpectrum"]),
        .executable(name: "MacSpectrumQuickLook", targets: ["MacSpectrumQuickLook"]),
    ],
    dependencies: [
        .package(url: "https://github.com/sparkle-project/Sparkle", from: "2.6.0"),
    ],
    targets: [
        .systemLibrary(name: "CSinclair", path: "ffi/include"),
        .target(name: "SinclairKit", dependencies: ["CSinclair"], path: "Apps/SinclairKit",
                linkerSettings: [.unsafeFlags(["-L\(Context.packageDirectory)/build/lib"])]),
        .target(name: "SinclairAgent", dependencies: ["SinclairKit"], path: "Tools/SinclairAgent"),
        .executableTarget(name: "macspectrum-mcp", dependencies: ["SinclairAgent"], path: "Tools/macspectrum-mcp"),
        .executableTarget(
            name: "MacSpectrum",
            dependencies: ["SinclairKit", "SinclairAgent", .product(name: "Sparkle", package: "Sparkle")],
            path: "Apps/MacSpectrum",
            exclude: ["Info.plist", "Resources"],
            // Sparkle.framework is embedded in Contents/Frameworks.
            linkerSettings: [.unsafeFlags(["-Xlinker", "-rpath", "-Xlinker", "@executable_path/../Frameworks"])]
        ),
        .target(name: "SinclairPreview", dependencies: ["SinclairKit"], path: "Tools/quicklook/Preview"),
        // An app extension, so the system starts it. scripts/build-app.sh puts it in the app.
        .executableTarget(
            name: "MacSpectrumQuickLook",
            dependencies: ["SinclairPreview"],
            path: "Tools/quicklook/Extension",
            swiftSettings: [.unsafeFlags(["-application-extension"])],
            linkerSettings: [.unsafeFlags(["-Xlinker", "-e", "-Xlinker", "_NSExtensionMain", "-Xlinker", "-application_extension"])]
        ),
        .testTarget(name: "SinclairAgentTests", dependencies: ["SinclairAgent", "SinclairPreview"], path: "Tests/SinclairAgentTests"),
    ],
    swiftLanguageModes: [.v5]
)
