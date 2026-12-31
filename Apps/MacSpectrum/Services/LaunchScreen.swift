import Foundation

/// What MacSpectrum shows when it opens.
enum LaunchScreen: String, CaseIterable, Identifiable {
    case welcome, console, library, network
    var id: String { rawValue }
    static let key = "launchScreen"
    var title: String {
        switch self {
        case .welcome: "The Welcome Screen"
        case .console: "A Computer"
        case .library: "The Game Library"
        case .network: "The Network Studio"
        }
    }
    static var preference: LaunchScreen { AppSettings.store.string(forKey: key).flatMap(LaunchScreen.init) ?? .welcome }
    nonisolated static let atLaunch: LaunchScreen = AppSettings.store.string(forKey: key).flatMap(LaunchScreen.init) ?? .welcome
}
