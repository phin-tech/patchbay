// Command model (`AppCommand`, `MenuSpot`, `MenuPlace`, `CommandContext`) driving the menu bar, row context menus,
// toolbar buttons, command palette (⌘K), and Keys sheet (⌘/).

import AppKit
import SwiftUI

enum MenuSpot: String, CaseIterable {
    case app
    case file
    case edit
    case viewTop
    case view
    case servers
    case clients
    case library
    case herdr
    case help

    var title: String {
        switch self {
        case .app: "Patchbay"
        case .file: "File"
        case .edit: "Edit"
        case .viewTop, .view: "View"
        case .servers: "Servers"
        case .clients: "Clients"
        case .library: "Library"
        case .herdr: "Herdr"
        case .help: "Help"
        }
    }

    var barTitle: String {
        self == .app ? ProcessInfo.processInfo.processName : title
    }
}

struct MenuPlace {
    let spot: MenuSpot
    var section = 0
    var submenu: String?
    var subsection = 0
}

@MainActor
struct CommandContext {
    let model: AppModel
    var serverName: String?
    var clientSlug: String?
    var libraryId: String?
    var fromPalette = false

    var windowReady: Bool {
        if serverName != nil || clientSlug != nil || libraryId != nil { return true }
        if model.palette.shown && !fromPalette { return false }
        if Driver.isDriving && !Driver.inForeground { return true }
        return NSApp.keyWindow.map { $0 === CommandActions.window } ?? false
    }
}

@MainActor
struct AppCommand: Identifiable {
    let id: String
    let name: String
    let place: MenuPlace
    var key: CommandKey?
    var keywords: [String] = []
    var inRowMenu = false
    var symbol: String?
    var windowBound = false
    var title: (CommandContext) -> String? = { _ in nil }
    var isShown: (CommandContext) -> Bool = { _ in true }
    var isEnabled: (CommandContext) -> Bool = { _ in true }
    var isOn: ((CommandContext) -> Bool)?
    let run: (CommandContext) -> Void

    func title(in context: CommandContext) -> String { title(context) ?? name }

    var path: String {
        [place.spot.title, place.submenu].compactMap(\.self).joined(separator: " › ")
    }

    var needsWindow: Bool { windowBound }

    func available(in context: CommandContext) -> Bool {
        isShown(context) && isEnabled(context) && (!needsWindow || context.windowReady)
    }

    func perform(in context: CommandContext) {
        guard available(in: context) else {
            FileHandle.standardError.write(Data("command \(id) not run: not available now\n".utf8))
            return
        }
        CommandHistory.shared.ran(id)
        run(context)
    }
}

@MainActor @Observable
final class CommandHistory {
    static let shared = CommandHistory()
    private static let key = "recentCommands"
    private(set) var recent: [String]

    private init() {
        recent = Driver.isDriving ? [] : UserDefaults.standard.stringArray(forKey: Self.key) ?? []
    }

    func ran(_ id: String) {
        recent.removeAll { $0 == id }
        recent.insert(id, at: 0)
        recent = Array(recent.prefix(20))
        if !Driver.isDriving { UserDefaults.standard.set(recent, forKey: Self.key) }
    }
}

@MainActor
enum CommandActions {
    static var openSettings: (() -> Void)?
    static var openMainWindow: (() -> Void)?
    static var openWelcomeWindow: (() -> Void)?
    static weak var window: NSWindow?

    static func openURL(_ link: String) {
        if Driver.isDriving {
            FileHandle.standardError.write(Data("would open \(link)\n".utf8))
            return
        }
        if let url = URL(string: link) { NSWorkspace.shared.open(url) }
    }
}
