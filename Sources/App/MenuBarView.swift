// Live macOS `MenuBarExtra` menu and attention-badged label (`docs/visual-design.md` §5.6).

import AppKit
import SwiftUI

struct MenuBarMenuView: View {
    let model: AppModel
    @Environment(\.openWindow) private var openWindow
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        if let overview = model.overview, overview.listening {
            Text("● Gateway listening · \(overview.endpoint)")
            Button("Copy Gateway URL") {
                copyToPasteboard(overview.url)
                model.showToast("Copied \(overview.url)")
            }
        } else {
            Text("Gateway stopped")
        }

        let attentionServers = model.servers.rows.filter {
            $0.state == .needsSecret || $0.state == .needsSignIn || $0.state == .failed
        }
        if !attentionServers.isEmpty || !model.servers.pendingTeams.isEmpty {
            Divider()
            ForEach(model.servers.pendingTeams, id: \.folder) { team in
                Button("\(team.name) — Review Update…") {
                    openMainAndSelect {
                        model.place = .servers
                        model.servers.openPendingReview(team.folder)
                    }
                }
            }
            ForEach(attentionServers, id: \.name) { server in
                let actionTitle: String = switch server.state {
                case .needsSecret: "\(server.name) — Add Secret…"
                case .needsSignIn: "\(server.name) — Sign In…"
                case .failed: "\(server.name) — Restart…"
                default: server.name
                }
                Button(actionTitle) {
                    openMainAndSelect {
                        model.place = .servers
                        model.servers.selectServer(server.name)
                    }
                }
            }
        }

        let runningServers = model.servers.rows.filter { $0.state == .running }
        if !runningServers.isEmpty {
            Divider()
            Text("Active Servers (\(runningServers.count))")
            ForEach(runningServers.prefix(8), id: \.name) { server in
                Button("● \(server.name)") {
                    openMainAndSelect {
                        model.place = .servers
                        model.servers.selectServer(server.name)
                    }
                }
            }
        }

        Divider()

        Button("Check Team Updates") {
            Task { await model.checkTeamUpdates() }
        }

        let hotkeySuffix = model.settings.flatMap { settings -> String? in
            guard !settings.hotkey.isEmpty else { return nil }
            let formatted = readHotkey(text: settings.hotkey)?.said ?? settings.hotkey
            return " (\(formatted))"
        } ?? ""
        Button("Open Patchbay\(hotkeySuffix)") {
            openMainAndSelect {}
        }

        Button("Settings…") {
            NSApp.activate()
            openSettings()
        }
        .keyboardShortcut(",")

        Divider()

        Button("Quit Patchbay") {
            NSApp.terminate(nil)
        }
        .keyboardShortcut("q")
    }

    private func openMainAndSelect(_ action: @MainActor () -> Void) {
        NSApp.setActivationPolicy(.regular)
        action()
        openWindow(id: "main")
        NSApp.activate()
    }
}

struct MenuBarStatusLabel: View {
    let model: AppModel
    @Environment(\.openWindow) private var openWindow
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        let count = model.totalAttentionCount
        Group {
            if count > 0 {
                Label("\(count)", systemImage: "cable.connector.horizontal")
            } else {
                Image(systemName: "cable.connector.horizontal")
            }
        }
        .task {
            if CommandActions.openMainWindow == nil {
                CommandActions.openMainWindow = { openWindow(id: "main") }
            }
            if CommandActions.openSettings == nil {
                CommandActions.openSettings = { openSettings() }
            }
            await model.initialLoad()
        }
    }
}
