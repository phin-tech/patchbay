// Placeholder container views wired in Slice 0 and replaced slice-by-slice in Slices 1–3 so each slice touches only
// its own files.

import SwiftUI

struct PatchBayContainerView: View {
    let model: AppModel

    var body: some View {
        ContentUnavailableView(
            "Patch Bay",
            systemImage: "cable.connector.horizontal",
            description: Text("Studio patch bay connects your clients, MCP servers, and skills.")
        )
    }
}

struct ServersContainerView: View {
    let model: AppModel

    var body: some View {
        MasterDetailSplit {
            List {
                Section("Servers") {
                    Label("Gateway ready", systemImage: "server.rack")
                }
            }
            .listStyle(.inset)
        } detail: {
            ContentUnavailableView(
                "No Server Selected",
                systemImage: "server.rack",
                description: Text("Choose a server from the list or press ⌘N to add one.")
            )
        }
    }
}

struct ClientsContainerView: View {
    let model: AppModel

    var body: some View {
        MasterDetailSplit {
            List {
                Section("Installed") {
                    Label("Clients", systemImage: "macwindow.on.rectangle")
                }
            }
            .listStyle(.inset)
        } detail: {
            ContentUnavailableView(
                "No Client Selected",
                systemImage: "macwindow.on.rectangle",
                description: Text("Choose an AI client to connect it to the Patchbay gateway.")
            )
        }
    }
}

struct LibraryContainerView: View {
    let model: AppModel
    let kind: LibraryPlaceKind

    var body: some View {
        MasterDetailSplit {
            List {
                Label(kind.rawValue.capitalized, systemImage: "book.closed")
            }
            .listStyle(.inset)
        } detail: {
            ContentUnavailableView(
                "Nothing Selected",
                systemImage: "book.closed",
                description: Text("Choose an item from the list.")
            )
        }
    }
}

struct SettingsContainerView: View {
    let model: AppModel

    var body: some View {
        Form {
            Section("General") {
                LabeledContent("Version", value: appVersion())
                if let endpoint = model.overview?.endpoint, !endpoint.isEmpty {
                    LabeledContent("Gateway", value: endpoint)
                }
            }
        }
        .formStyle(.grouped)
        .frame(width: 480, height: 320)
    }
}

struct WelcomeContainerView: View {
    let model: AppModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Welcome to Patchbay")
                .font(.system(size: 22, weight: .semibold))
            Text("One local MCP gateway and skills library for every AI tool on your Mac.")
                .font(.system(size: 13))
                .foregroundStyle(.secondary)
        }
        .padding(28)
        .frame(width: 560, height: 420)
    }
}

struct MenuBarContainerMenu: View {
    let model: AppModel
    @Environment(\.openWindow) private var openWindow
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        if let overview = model.overview, overview.listening {
            Text("● Gateway listening · \(overview.endpoint)")
            Button("Copy Gateway URL") { copyToPasteboard(overview.url) }
        } else {
            Text("Gateway stopped")
        }
        Divider()
        Button("Open Patchbay") {
            openWindow(id: "main")
            NSApp.activate()
        }
        Button("Settings…") {
            NSApp.activate()
            openSettings()
        }
        .keyboardShortcut(",")
        Divider()
        Button("Quit Patchbay") { NSApp.terminate(nil) }
            .keyboardShortcut("q")
    }
}

struct MenuBarContainerLabel: View {
    let model: AppModel

    var body: some View {
        if model.totalAttentionCount > 0 {
            Label("\(model.totalAttentionCount)", systemImage: "cable.connector.horizontal")
        } else {
            Image(systemName: "cable.connector.horizontal")
        }
    }
}
