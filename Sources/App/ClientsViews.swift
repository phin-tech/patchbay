// Master-detail views for the `Clients` place (`docs/visual-design.md` §5.4):
// Installed + collapsed `Not Found on This Mac` disclosure group, connection header, `Take Over` banner,
// and `.formStyle(.grouped)` detail with Profile picker, 3-segment Layout picker, and selectable config path.

import AppKit
import SwiftUI

struct ClientsWorkspaceView: View {
    @Bindable var model: AppModel
    @Bindable var clients: ClientsModel

    var body: some View {
        MasterDetailSplit {
            ClientsListView(model: model, clients: clients)
        } detail: {
            if let client = clients.selectedClient {
                ClientDetailView(client: client, model: model, clients: clients)
            } else {
                ContentUnavailableView(
                    "No Client Selected",
                    systemImage: "macwindow.on.rectangle",
                    description: Text("Choose an AI client to connect it to the Patchbay gateway.")
                )
            }
        }
    }
}

private struct ClientsListView: View {
    let model: AppModel
    @Bindable var clients: ClientsModel
    @State private var showNotFound = false

    var body: some View {
        let installed = clients.installedClients
        let notFound = clients.notFoundClients
        let selectionBinding = Binding<String?>(
            get: { clients.selectedClient?.slug },
            set: { next in
                if let next { clients.selectClient(next) }
            }
        )

        List(selection: selectionBinding) {
            if !installed.isEmpty {
                Section("Installed") {
                    ForEach(installed, id: \.slug) { client in
                        ClientListRow(client: client)
                            .tag(client.slug)
                            .contextMenu {
                                CommandMenuContent(spot: .clients, context: CommandContext(model: model), rowMenu: true)
                            }
                    }
                }
            }

            if !notFound.isEmpty {
                Section {
                    DisclosureGroup("Not Found on This Mac (\(notFound.count))", isExpanded: $showNotFound) {
                        ForEach(notFound, id: \.slug) { client in
                            ClientListRow(client: client)
                                .tag(client.slug)
                                .contextMenu {
                                    CommandMenuContent(spot: .clients, context: CommandContext(model: model), rowMenu: true)
                                }
                        }
                    }
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(.secondary)
                }
            }
        }
        .listStyle(.inset)
        .onAppear {
            if installed.isEmpty {
                showNotFound = true
            }
        }
    }
}

private struct ClientListRow: View {
    let client: ClientRowView

    var body: some View {
        HStack(spacing: 10) {
            Circle()
                .fill(client.connected ? StatusPalette.running : Color.clear)
                .overlay(
                    Circle().stroke(
                        client.connected ? StatusPalette.running : Color.secondary.opacity(0.45),
                        lineWidth: 1.5
                    )
                )
                .frame(width: 8, height: 8)
                .accessibilityHidden(true)

            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: client.name)
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(client.detected ? .primary : .secondary)
                Text(client.connected ? "Connected · \(client.reachLabel)" : client.reachLabel)
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }

            Spacer(minLength: 4)

            if !client.unmanagedServers.isEmpty {
                Image(systemName: "tray.and.arrow.down")
                    .font(.system(size: 11))
                    .foregroundStyle(StatusPalette.attention)
                    .help("\(client.unmanagedServers.count) unmanaged servers in config")
            }
        }
        .padding(.vertical, 3)
    }
}

private struct ClientDetailView: View {
    let client: ClientRowView
    let model: AppModel
    @Bindable var clients: ClientsModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                header

                if let err = clients.bannerError {
                    Label(err, systemImage: "exclamationmark.triangle.fill")
                        .font(.system(size: 12))
                        .foregroundStyle(StatusPalette.danger)
                }

                if !client.unmanagedServers.isEmpty {
                    TakeOverBanner(client: client, isWorking: clients.isWorking) {
                        Task { await clients.takeOver(client.slug, app: model) }
                    }
                }

                Form {
                    Section("Gateway") {
                        Picker(
                            "Servers",
                            selection: Binding(
                                get: { profileTag(for: client) },
                                set: { next in
                                    Task {
                                        if next == "__custom__" {
                                            let initial = client.customServers.isEmpty
                                                ? clients.availableServers
                                                : client.customServers
                                            await clients.setCustomServers(client.slug, servers: initial, app: model)
                                        } else {
                                            await clients.setProfile(client.slug, profileName: next, app: model)
                                        }
                                    }
                                }
                            )
                        ) {
                            Text("Every enabled server (default)").tag("default")
                            if !clients.profiles.isEmpty {
                                Divider()
                                ForEach(clients.profiles, id: \.name) { profile in
                                    Text(verbatim: profile.name).tag(profile.name)
                                }
                            }
                            Divider()
                            Text("Custom selection…").tag("__custom__")
                        }

                        if client.profileMode == .custom {
                            VStack(alignment: .leading, spacing: 6) {
                                Text("Custom servers for \(client.name)")
                                    .font(.system(size: 11.5))
                                    .foregroundStyle(.secondary)
                                ForEach(clients.availableServers, id: \.self) { server in
                                    Toggle(
                                        server,
                                        isOn: Binding(
                                            get: { client.customServers.contains(server) },
                                            set: { on in
                                                var next = client.customServers
                                                if on {
                                                    if !next.contains(server) { next.append(server) }
                                                } else {
                                                    next.removeAll { $0 == server }
                                                }
                                                Task {
                                                    await clients.setCustomServers(
                                                        client.slug,
                                                        servers: next,
                                                        app: model
                                                    )
                                                }
                                            }
                                        )
                                    )
                                }
                            }
                            .padding(.vertical, 4)
                        }

                        VStack(alignment: .leading, spacing: 6) {
                            Picker(
                                "Endpoint layout",
                                selection: Binding(
                                    get: { client.layout },
                                    set: { next in
                                        Task { await clients.setLayout(client.slug, layout: next, app: model) }
                                    }
                                )
                            ) {
                                Text("Single Entry").tag(ClientLayoutMode.oneEntry)
                                Text("Per Server").tag(ClientLayoutMode.perServer)
                                Text("Compact").tag(ClientLayoutMode.compact)
                            }
                            .pickerStyle(.segmented)

                            Text(layoutDescriptionAttributed(client.layout))
                                .font(.system(size: 11.5))
                                .foregroundStyle(.secondary)
                        }
                    }

                    Section("Configuration") {
                        LabeledContent("Config file") {
                            HStack(spacing: 6) {
                                Text(verbatim: client.configPath)
                                    .font(.system(size: 12, design: .monospaced))
                                    .textSelection(.enabled)
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                                Button {
                                    if !Driver.isDriving {
                                        NSWorkspace.shared.activateFileViewerSelecting([
                                            URL(filePath: client.rawConfigPath)
                                        ])
                                    }
                                } label: {
                                    Image(systemName: "folder")
                                        .font(.system(size: 11))
                                }
                                .buttonStyle(.borderless)
                                .help("Reveal in Finder")

                                Button {
                                    if !Driver.isDriving {
                                        NSWorkspace.shared.open(URL(filePath: client.rawConfigPath))
                                    }
                                } label: {
                                    Image(systemName: "arrow.up.forward.app")
                                        .font(.system(size: 11))
                                }
                                .buttonStyle(.borderless)
                                .help("Open in Editor")
                            }
                        }

                        if !client.entriesPreview.isEmpty {
                            LabeledContent("Gateway entries") {
                                Text(verbatim: client.entriesPreview.joined(separator: ", "))
                                    .font(.system(size: 12, design: .monospaced))
                                    .foregroundStyle(.secondary)
                                    .textSelection(.enabled)
                            }
                        }
                    }
                }
                .formStyle(.grouped)
                .scrollDisabled(true)
            }
            .padding(24)
        }
    }

    private var header: some View {
        HStack(alignment: .top, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: client.name)
                    .font(.system(size: 22, weight: .semibold))
                HStack(spacing: 6) {
                    Circle()
                        .fill(client.connected ? StatusPalette.running : Color.secondary.opacity(0.4))
                        .frame(width: 8, height: 8)
                    Text(client.connected ? "Connected" : "Not connected")
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(client.connected ? StatusPalette.running : .secondary)
                    Text("· \(client.reachLabel)")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                }
            }
            Spacer()
            if client.connected {
                Button("Disconnect") {
                    Task { await clients.disconnect(client.slug, app: model) }
                }
                .buttonStyle(.bordered)
                .disabled(clients.isWorking)
            } else {
                Button("Connect") {
                    Task { await clients.connect(client.slug, app: model) }
                }
                .buttonStyle(.borderedProminent)
                .disabled(clients.isWorking)
            }
        }
    }

    private func profileTag(for client: ClientRowView) -> String {
        switch client.profileMode {
        case .default: "default"
        case .named: client.profileName
        case .custom: "__custom__"
        }
    }

    private func layoutDescriptionAttributed(_ layout: ClientLayoutMode) -> AttributedString {
        let raw = switch layout {
        case .oneEntry:
            "Writes one `patchbay` entry exposing every enabled tool under its server namespace."
        case .perServer:
            "Writes one entry per server (`patchbay-<server>`) so the client toggles each individually."
        case .compact:
            "Writes one `patchbay` entry with `search_tools`, `describe_tool`, and `call_tool`."
        }
        return (try? AttributedString(markdown: raw)) ?? AttributedString(raw.replacingOccurrences(of: "`", with: ""))
    }
}

private struct TakeOverBanner: View {
    let client: ClientRowView
    let isWorking: Bool
    let onTakeOver: () -> Void

    var body: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text("Unmanaged servers in \(client.name)")
                    .font(.system(size: 13, weight: .semibold))
                Text(
                    "Found \(client.unmanagedServers.joined(separator: ", ")). Taking over moves these into patchbay.toml and Keychain, backing up the client config."
                )
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
            }
            Spacer()
            Button("Take Over…", action: onTakeOver)
                .buttonStyle(.borderedProminent)
                .disabled(isWorking)
        }
        .padding(14)
        .background(RoundedRectangle(cornerRadius: 8).fill(StatusPalette.attention.opacity(0.08)))
        .overlay(RoundedRectangle(cornerRadius: 8).stroke(StatusPalette.attention.opacity(0.28), lineWidth: 1))
    }
}
