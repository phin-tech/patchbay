// Native fixed-toolbar macOS Settings window (`⌘,`) with `General`, `Gateway`, `Paths`, and `Updates` tabs
// using `.formStyle(.grouped)` (`docs/visual-design.md` §5.6).

import AppKit
import ServiceManagement
import SwiftUI

struct SettingsWindowView: View {
    @Bindable var model: AppModel
    @State private var cliState: CliInstallState?
    @State private var skillFolders: [ClientSkillFolderRow] = []
    @State private var launchAtLogin = SMAppService.mainApp.status == .enabled

    var body: some View {
        TabView {
            generalTab
                .tabItem { Label("General", systemImage: "gearshape") }
            gatewayTab
                .tabItem { Label("Gateway", systemImage: "server.rack") }
            pathsTab
                .tabItem { Label("Paths", systemImage: "folder") }
            updatesTab
                .tabItem { Label("Updates", systemImage: "arrow.down.circle") }
        }
        .frame(width: 540, height: 420)
        .task {
            await refreshCliState()
            skillFolders = await model.engine.clientSkillFolders()
        }
    }

    private var generalTab: some View {
        Form {
            Section("Startup & Window") {
                Toggle("Open Patchbay at login", isOn: Binding(
                    get: { launchAtLogin },
                    set: { next in
                        launchAtLogin = next
                        if !Driver.isDriving {
                            do {
                                if next {
                                    try SMAppService.mainApp.register()
                                } else {
                                    try SMAppService.mainApp.unregister()
                                }
                            } catch {
                                launchAtLogin = SMAppService.mainApp.status == .enabled
                            }
                        }
                    }
                ))

                Toggle("Hide Dock icon when all windows are closed", isOn: Binding(
                    get: { model.settings?.hideDock ?? false },
                    set: { next in
                        Task { await model.updateSettings { $0.hideDock = next } }
                    }
                ))

                LabeledContent("Global shortcut") {
                    HotkeyRecorderField(
                        current: model.settings?.hotkey ?? "ctrl-opt-cmd-space",
                        onSave: { recorded in
                            Task {
                                await model.updateSettings { $0.hotkey = recorded }
                                if let parsed = readHotkey(text: recorded), !Driver.isDriving {
                                    _ = GlobalHotkey.shared.register(parsed)
                                }
                            }
                        }
                    )
                }
            }

            Section("Patch Bay & Appearance") {
                Toggle("Show Patch Bay workspace", isOn: Binding(
                    get: { model.settings?.patchBay ?? true },
                    set: { next in Task { await model.updateSettings { $0.patchBay = next } } }
                ))
                Toggle("Show Servers on Patch Bay", isOn: Binding(
                    get: { model.settings?.patchBayServers ?? true },
                    set: { next in Task { await model.updateSettings { $0.patchBayServers = next } } }
                ))
                Toggle("Show Skills on Patch Bay", isOn: Binding(
                    get: { model.settings?.patchBaySkills ?? true },
                    set: { next in Task { await model.updateSettings { $0.patchBaySkills = next } } }
                ))

                Picker("Appearance", selection: Binding(
                    get: { model.settings?.appearance ?? .system },
                    set: { next in Task { await model.updateSettings { $0.appearance = next } } }
                )) {
                    Text("System").tag(AppearanceMode.system)
                    Text("Light").tag(AppearanceMode.light)
                    Text("Dark").tag(AppearanceMode.dark)
                }

                LabeledContent("Text size") {
                    HStack(spacing: 8) {
                        Button("Smaller") { Task { await model.stepTextScale(-1) } }
                        Text("\(Int(((model.settings?.textScale ?? 1.0) * 100).rounded()))%")
                            .font(.system(size: 12, design: .monospaced))
                            .monospacedDigit()
                            .frame(width: 44)
                        Button("Larger") { Task { await model.stepTextScale(1) } }
                        Button("Reset") { Task { await model.stepTextScale(0) } }
                    }
                }
            }
        }
        .formStyle(.grouped)
    }

    private var gatewayTab: some View {
        Form {
            Section("Command-Line Tool") {
                LabeledContent("Status") {
                    HStack(spacing: 10) {
                        Text(cliStatusText)
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                        Button("Install…") {
                            Task {
                                await model.installCommandLineTool()
                                await refreshCliState()
                            }
                        }
                    }
                }
                if let path = cliState?.linkPath {
                    LabeledContent("Location") {
                        Text(verbatim: path)
                            .font(.system(size: 12, design: .monospaced))
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                    }
                }
            }

            Section("Team Subscriptions") {
                Toggle("Check subscribed teams hourly", isOn: Binding(
                    get: { model.settings?.checkTeams ?? true },
                    set: { next in Task { await model.updateSettings { $0.checkTeams = next } } }
                ))

                if model.servers.teams.isEmpty {
                    Text("No team subscriptions yet.")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(model.servers.teams, id: \.folder) { team in
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(verbatim: team.name)
                                    .font(.system(size: 13, weight: .medium))
                                Text(verbatim: "\(team.origin) · \(team.url) (\(team.shortCommit))")
                                    .font(.system(size: 11, design: .monospaced))
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                            }
                            Spacer()
                            Button("Remove", role: .destructive) {
                                Task { await model.servers.removeTeam(team.folder, app: model) }
                            }
                            .controlSize(.small)
                        }
                    }
                }
            }
        }
        .formStyle(.grouped)
    }

    private var pathsTab: some View {
        Form {
            Section("Core Files") {
                if let manifest = model.overview?.manifestPath {
                    LabeledContent("Manifest") {
                        Text(verbatim: manifest)
                            .font(.system(size: 12, design: .monospaced))
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                    }
                }
            }

            Section("Client Skills Folders") {
                ForEach(skillFolders, id: \.slug) { row in
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: row.name)
                                .font(.system(size: 13, weight: .medium))
                            Text(verbatim: row.customPath ?? row.defaultPath)
                                .font(.system(size: 11.5, design: .monospaced))
                                .foregroundStyle(row.customPath != nil ? .primary : .secondary)
                                .textSelection(.enabled)
                        }
                        Spacer()
                        if row.customPath != nil {
                            Button("Reset") {
                                Task {
                                    skillFolders = (try? await model.engine.setClientSkillFolder(
                                        clientSlug: row.slug,
                                        folder: nil
                                    )) ?? skillFolders
                                }
                            }
                            .controlSize(.small)
                        }
                    }
                }
            }
        }
        .formStyle(.grouped)
    }

    private var updatesTab: some View {
        Form {
            Section("Patchbay") {
                LabeledContent("Version", value: appVersion())
                LabeledContent("Software updates") {
                    Button("Check for Updates…") {
                        UpdateChecker.shared.checkForUpdates()
                    }
                }
                Toggle("Include beta releases", isOn: Binding(
                    get: { model.settings?.betaUpdates ?? false },
                    set: { next in Task { await model.updateSettings { $0.betaUpdates = next } } }
                ))
            }
        }
        .formStyle(.grouped)
    }

    private var cliStatusText: String {
        guard let cliState else { return "Checking…" }
        return switch cliState.status {
        case .current: "Installed"
        case .notInstalled: "Not installed"
        case .other: "Points to another binary"
        }
    }

    private func refreshCliState() async {
        guard let exe = Bundle.main.executableURL?.path(percentEncoded: false) else { return }
        let home = await model.engine.clientHomePath()
        cliState = await model.engine.cliState(binary: exe, home: home)
    }
}

private extension Engine {
    @concurrent func clientSkillFolders() async -> [ClientSkillFolderRow] {
        core.clientSkillFolders()
    }

    @concurrent func setClientSkillFolder(clientSlug: String, folder: String?) async throws -> [ClientSkillFolderRow] {
        try core.setClientSkillFolder(clientSlug: clientSlug, folder: folder)
    }
}

private struct HotkeyRecorderField: View {
    let current: String
    let onSave: (String) -> Void
    @State private var text = ""

    var body: some View {
        HStack(spacing: 6) {
            TextField("", text: $text, prompt: Text("ctrl-opt-cmd-space"))
                .labelsHidden()
                .font(.system(size: 12, design: .monospaced))
                .textFieldStyle(.roundedBorder)
                .frame(width: 190)
                .onSubmit { onSave(text) }
            Button("Apply") {
                onSave(text)
            }
            .controlSize(.small)
        }
        .onAppear { text = current }
        .onChange(of: current) { _, next in text = next }
    }
}
