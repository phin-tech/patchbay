// Every Command in Patchbay, in menu order. The menu bar, row context menus, toolbar buttons, Command Palette (⌘K),
// and Keys sheet (⌘/) read from `AppCommands.all`, and `scripts/drive light "commands; shortcuts"` enforces 1:1 parity.

import AppKit
import SwiftUI

@MainActor
enum AppCommands {
    static var all: [AppCommand] {
        app + file + edit + viewTop + view + servers + clients + library + herdr + help
    }

    static func command(_ id: String) -> AppCommand? {
        all.first { $0.id == id }
    }

    static func run(_ id: String, _ model: AppModel) {
        command(id)?.perform(in: CommandContext(model: model))
    }

    static let headings: [MenuSpot: [Int: String]] = [:]
    static let submenuSymbols: [String: String] = [:]

    // MARK: Patchbay menu

    static let app: [AppCommand] = [
        AppCommand(
            id: "app.check-updates",
            name: "Check for Updates…",
            place: MenuPlace(spot: .app),
            keywords: ["sparkle", "upgrade", "version"]
        ) { _ in
            UpdateChecker.shared.checkForUpdates()
        },
        AppCommand(
            id: "app.install-cli",
            name: "Install Command Line Tool…",
            place: MenuPlace(spot: .app),
            keywords: ["cli", "terminal", "path", "bridge"]
        ) { context in
            Task { await context.model.installCommandLineTool() }
        },
    ]

    // MARK: File menu

    static let file: [AppCommand] = [
        AppCommand(
            id: "file.open-window",
            name: "Show Main Window",
            place: MenuPlace(spot: .file),
            keywords: ["window", "open"]
        ) { _ in
            CommandActions.openMainWindow?()
            if !Driver.isDriving { NSApp.activate() }
        },
    ]

    // MARK: Edit menu

    static let edit: [AppCommand] = [
        AppCommand(
            id: "edit.undo",
            name: "Undo",
            place: MenuPlace(spot: .edit, section: 0),
            key: CommandKey("z"),
            keywords: ["revert", "back"],
            isEnabled: { $0.model.undoManager.canUndo }
        ) { context in
            context.model.undoManager.undo()
        },
        AppCommand(
            id: "edit.redo",
            name: "Redo",
            place: MenuPlace(spot: .edit, section: 0),
            key: CommandKey("z", [.command, .shift]),
            keywords: ["again", "forward"],
            isEnabled: { $0.model.undoManager.canRedo }
        ) { context in
            context.model.undoManager.redo()
        },
        AppCommand(
            id: "view.filter",
            name: "Filter",
            place: MenuPlace(spot: .edit, section: 1),
            key: CommandKey("f"),
            keywords: ["search", "find", "query"],
            windowBound: true,
            isEnabled: { $0.model.place != .patchBay }
        ) { context in
            context.model.filterFocused = true
        },
    ]

    // MARK: View menu

    static let viewTop: [AppCommand] = [
        AppCommand(
            id: "app.palette",
            name: "Command Palette…",
            place: MenuPlace(spot: .viewTop),
            key: CommandKey("k"),
            keywords: ["commands", "search", "run", "jump"]
        ) { context in
            context.model.palette.open()
        },
    ]

    static let view: [AppCommand] = Place.allCases.enumerated().map { index, place in
        AppCommand(
            id: "view.\(place.rawValue)",
            name: place.title,
            place: MenuPlace(spot: .view, section: 0),
            key: CommandKey(Character("\(index + 1)")),
            keywords: ["go", "place", "sidebar", place.title.lowercased()],
            isShown: { place != .patchBay || ($0.model.settings?.patchBay ?? true) },
            isOn: { $0.model.place == place }
        ) { context in
            context.model.place = place
        }
    } + [
        AppCommand(
            id: "go.next",
            name: "Next Item",
            place: MenuPlace(spot: .view, section: 1),
            key: CommandKey(key: .downArrow, [.command, .option]),
            keywords: ["down", "row", "select"],
            windowBound: true,
            isEnabled: { $0.model.canSelectAdjacent }
        ) { context in
            context.model.selectAdjacent(1)
        },
        AppCommand(
            id: "go.previous",
            name: "Previous Item",
            place: MenuPlace(spot: .view, section: 1),
            key: CommandKey(key: .upArrow, [.command, .option]),
            keywords: ["up", "row", "select"],
            windowBound: true,
            isEnabled: { $0.model.canSelectAdjacent }
        ) { context in
            context.model.selectAdjacent(-1)
        },
        AppCommand(
            id: "view.patch-bay-servers",
            name: "Servers on the Patch Bay",
            place: MenuPlace(spot: .view, section: 2),
            keywords: ["rack", "cables", "show", "hide"],
            isShown: { $0.model.settings?.patchBay ?? true },
            isOn: { $0.model.settings?.patchBayServers ?? true }
        ) { context in
            Task { await context.model.toggleRackSection(servers: true) }
        },
        AppCommand(
            id: "view.patch-bay-skills",
            name: "Skills on the Patch Bay",
            place: MenuPlace(spot: .view, section: 2),
            keywords: ["rack", "cables", "show", "hide"],
            isShown: { $0.model.settings?.patchBay ?? true },
            isOn: { $0.model.settings?.patchBaySkills ?? true }
        ) { context in
            Task { await context.model.toggleRackSection(servers: false) }
        },
        AppCommand(
            id: "view.bigger-text",
            name: "Bigger Text",
            place: MenuPlace(spot: .view, section: 3),
            key: CommandKey("="),
            keywords: ["zoom", "font", "scale", "larger"],
            isEnabled: { ($0.model.settings?.textScale ?? 1.0) < 2.0 }
        ) { context in
            Task { await context.model.stepTextScale(1) }
        },
        AppCommand(
            id: "view.smaller-text",
            name: "Smaller Text",
            place: MenuPlace(spot: .view, section: 3),
            key: CommandKey("-"),
            keywords: ["zoom", "font", "scale"],
            isEnabled: { ($0.model.settings?.textScale ?? 1.0) > 0.85 }
        ) { context in
            Task { await context.model.stepTextScale(-1) }
        },
        AppCommand(
            id: "view.actual-text",
            name: "Actual Text Size",
            place: MenuPlace(spot: .view, section: 3),
            key: CommandKey("0"),
            keywords: ["zoom", "font", "reset"],
            isEnabled: { abs(($0.model.settings?.textScale ?? 1.0) - 1.0) > 0.001 }
        ) { context in
            Task { await context.model.stepTextScale(0) }
        },
    ]

    // MARK: Servers menu

    static var servers: [AppCommand] {
        [
            AppCommand(
                id: "servers.add",
                name: "Add Server…",
                place: MenuPlace(spot: .servers, section: 0),
                key: CommandKey("n"),
                keywords: ["new", "catalog", "paste", "mcp"],
                symbol: "plus"
            ) { context in
                context.model.openAddServerSheet()
            },
            AppCommand(
                id: "teams.subscribe",
                name: "Subscribe to a Team…",
                place: MenuPlace(spot: .servers, section: 0),
                key: CommandKey("n", [.command, .shift]),
                keywords: ["git", "repository", "shared", "manifest"],
                symbol: "person.2"
            ) { context in
                context.model.openSubscribeTeamSheet()
            },
            AppCommand(
                id: "teams.subscribe-litellm",
                name: "Subscribe to LiteLLM…",
                place: MenuPlace(spot: .servers, section: 0),
                keywords: ["proxy", "team", "mcp"]
            ) { context in
                context.model.openSubscribeLiteLlmSheet()
            },
            AppCommand(
                id: "servers.import",
                name: "Import from Your Clients…",
                place: MenuPlace(spot: .servers, section: 0),
                keywords: ["adopt", "take over", "claude", "cursor", "codex"]
            ) { context in
                Task { await context.model.openImportServersSheet() }
            },
            AppCommand(
                id: "servers.export",
                name: "Export Servers…",
                place: MenuPlace(spot: .servers, section: 0),
                keywords: ["share", "toml", "team"]
            ) { context in
                context.model.openExportServersSheet()
            },
        ] + ServerCommands.contextual + [
            AppCommand(
                id: "teams.check",
                name: "Check Teams for Changes",
                place: MenuPlace(spot: .servers, section: 2),
                keywords: ["fetch", "git", "subscription", "pending"],
                symbol: "arrow.triangle.2.circlepath"
            ) { context in
                Task { await context.model.checkTeamUpdates() }
            },
            AppCommand(
                id: "servers.reload",
                name: "Reload Servers",
                place: MenuPlace(spot: .servers, section: 3),
                key: CommandKey("r"),
                keywords: ["refresh", "manifest", "restart"],
                symbol: "arrow.clockwise"
            ) { context in
                Task { await context.model.reloadAll() }
            },
            AppCommand(
                id: "servers.edit",
                name: "Edit patchbay.toml…",
                place: MenuPlace(spot: .servers, section: 3),
                key: CommandKey("e"),
                keywords: ["manifest", "config", "toml", "file"],
                symbol: "doc.text"
            ) { context in
                context.model.editManifestInDefaultApp()
            },
            AppCommand(
                id: "gateway.copy-url",
                name: "Copy Gateway URL",
                place: MenuPlace(spot: .servers, section: 3),
                key: CommandKey("c", [.command, .shift]),
                keywords: ["endpoint", "http", "localhost", "mcp"],
                symbol: "doc.on.doc",
                isEnabled: { $0.model.overview?.listening == true }
            ) { context in
                if let url = context.model.overview?.url, !url.isEmpty {
                    copyToPasteboard(url)
                    context.model.showToast("Copied \(url)")
                }
            },
        ]
    }

    // MARK: Clients menu

    static var clients: [AppCommand] {
        ClientCommands.all
    }

    // MARK: Library menu (Skills, Agents, Instructions)

    static var library: [AppCommand] {
        LibraryCommands.all
    }

    // MARK: Herdr menu (Mods & Layouts)

    static var herdr: [AppCommand] {
        HerdrCommands.all
    }

    // MARK: Help menu

    static let help: [AppCommand] = [
        AppCommand(
            id: "app.welcome",
            name: "Welcome to Patchbay",
            place: MenuPlace(spot: .help, section: 0),
            keywords: ["onboarding", "first", "intro"]
        ) { _ in
            CommandActions.openWelcomeWindow?()
            if !Driver.isDriving { NSApp.activate() }
        },
        AppCommand(
            id: "app.tour",
            name: "Take the Tour",
            place: MenuPlace(spot: .help, section: 0),
            keywords: ["guide", "walkthrough", "overview"]
        ) { context in
            context.model.startTour()
        },
        AppCommand(
            id: "app.keys",
            name: "Keys…",
            place: MenuPlace(spot: .help, section: 1),
            key: CommandKey("/"),
            keywords: ["shortcuts", "hotkeys", "bindings"]
        ) { context in
            context.model.showingKeysSheet = true
        },
        AppCommand(
            id: "app.logs",
            name: "Show Logs in Finder",
            place: MenuPlace(spot: .help, section: 1),
            keywords: ["debug", "crash", "diagnostics"]
        ) { _ in
            if !Driver.isDriving {
                try? FileManager.default.createDirectory(at: AppLog.folder, withIntermediateDirectories: true)
                NSWorkspace.shared.activateFileViewerSelecting([AppLog.folder])
            }
        },
    ]
}

/// Extension hooks populated by Slice 1 and Slice 2 command modules.
@MainActor
enum ServerCommands {
    static var contextual: [AppCommand] {
        ServersCommandSet.commands
    }
}

@MainActor
enum ClientCommands {
    static var all: [AppCommand] {
        ClientsCommandSet.commands
    }
}

@MainActor
enum LibraryCommands {
    static var all: [AppCommand] {
        LibraryCommandSet.commands
    }
}

@MainActor
enum HerdrCommands {
    static var all: [AppCommand] {
        HerdrCommandSet.commands
    }
}
