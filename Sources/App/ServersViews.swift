// Master-detail views for the `Servers` place: 52pt server rows with shape+color indicators, inline Key required /
// Sign in / Failed action banners, native sortable Tools `Table`, and unified TOML `PendingTeamDiffView`.

import SwiftUI

struct ServersWorkspaceView: View {
    @Bindable var model: AppModel
    @Bindable var servers: ServersModel

    var body: some View {
        MasterDetailSplit {
            VStack(spacing: 0) {
                if let pending = servers.pendingTeams.first {
                    PendingTeamBanner(pending: pending) {
                        servers.openPendingReview(pending.folder)
                    }
                    Divider()
                }
                ServerListView(model: model, servers: servers)
            }
        } detail: {
            if let pending = servers.reviewingTeam {
                PendingTeamDiffView(pending: pending, model: model, servers: servers)
            } else if let server = servers.selectedServer {
                ServerDetailView(server: server, model: model, servers: servers)
            } else {
                ContentUnavailableView(
                    model.filterText.isEmpty ? "No Servers Yet" : "No Servers Match",
                    systemImage: "server.rack",
                    description: Text(
                        model.filterText.isEmpty
                            ? "Add one from the Catalog or by pasting its config, command, or URL."
                            : "Clear or adjust the toolbar filter to see all servers."
                    )
                )
            }
        }
        .sheet(item: $servers.activeSheet) { sheet in
            switch sheet {
            case .addServer(let initialTab):
                AddServerSheet(model: model, servers: servers, initialTab: initialTab)
            case .editServer(let form):
                EditServerSheet(model: model, servers: servers, initialForm: form)
            case .subscribeTeam:
                SubscribeTeamSheet(model: model, servers: servers)
            case .subscribeLiteLlm:
                SubscribeLiteLlmSheet(model: model, servers: servers)
            case .importServers(let gathered):
                ImportServersSheet(model: model, servers: servers, gathered: gathered)
            case .exportServers:
                ExportServersSheet(model: model, servers: servers)
            }
        }
    }
}

private struct PendingTeamBanner: View {
    let pending: PendingTeamView
    let onView: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.system(size: 12))
                .foregroundStyle(StatusPalette.attention)
                .accessibilityHidden(true)
            Text("\(pending.name) updated")
                .font(.system(size: 12, weight: .medium))
                .lineLimit(1)
            Spacer()
            Button("View", action: onView)
                .buttonStyle(.bordered)
                .controlSize(.small)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(StatusPalette.attention.opacity(0.08))
    }
}

private struct ServerListView: View {
    let model: AppModel
    @Bindable var servers: ServersModel

    var body: some View {
        let selectionBinding = Binding<String?>(
            get: { servers.reviewingTeamFolder == nil ? servers.selectedName : nil },
            set: { next in
                if let next {
                    servers.selectServer(next)
                }
            }
        )
        List(selection: selectionBinding) {
            ForEach(servers.rows, id: \.name) { server in
                ServerListRow(
                    server: server,
                    selected: servers.reviewingTeamFolder == nil && servers.selectedServer?.name == server.name,
                    onToggle: { enabled in
                        Task { await servers.setEnabled(server.name, enabled: enabled, app: model) }
                    }
                )
                .tag(server.name)
                .contextMenu {
                    CommandMenuContent(spot: .servers, context: CommandContext(model: model), rowMenu: true)
                }
            }
        }
        .listStyle(.inset)
    }
}

private struct ServerListRow: View {
    let server: ServerRowView
    let selected: Bool
    let onToggle: (Bool) -> Void
    @State private var hovered = false

    var body: some View {
        HStack(spacing: 10) {
            ServerStatusGlyph(state: server.state, size: 8)
                .frame(width: 12, alignment: .center)

            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: server.name)
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(server.offered ? .secondary : .primary)
                    .lineLimit(1)

                HStack(spacing: 4) {
                    Text(verbatim: server.summary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    if let team = server.team, !server.offered {
                        Text(verbatim: "· \(team)")
                            .lineLimit(1)
                    }
                }
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
            }

            Spacer(minLength: 6)

            if !server.offered || hovered || selected {
                Toggle(
                    "Enable \(server.name)",
                    isOn: Binding(get: { server.enabled }, set: onToggle)
                )
                .labelsHidden()
                .toggleStyle(.switch)
                .controlSize(.mini)
            }
        }
        .padding(.vertical, 4)
        .frame(minHeight: 44)
        .onHover { hovered = $0 }
    }
}

struct ServerStatusGlyph: View {
    let state: ServerVisualState
    var size: CGFloat = 8

    var body: some View {
        switch state {
        case .running:
            Circle()
                .fill(StatusPalette.running)
                .frame(width: size, height: size)
        case .starting:
            Circle()
                .fill(StatusPalette.attention)
                .frame(width: size, height: size)
        case .idle:
            Circle()
                .stroke(.secondary, lineWidth: 1.5)
                .frame(width: size, height: size)
        case .needsSecret:
            Image(systemName: "diamond.fill")
                .font(.system(size: size + 1))
                .foregroundStyle(StatusPalette.attention)
        case .needsSignIn:
            Image(systemName: "arrow.up.right")
                .font(.system(size: size + 1, weight: .semibold))
                .foregroundStyle(StatusPalette.attention)
        case .failed:
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.system(size: size + 2))
                .foregroundStyle(StatusPalette.danger)
        case .offered, .off:
            Circle()
                .stroke(.tertiary, lineWidth: 1.5)
                .frame(width: size, height: size)
        }
    }
}

private struct ServerDetailView: View {
    let server: ServerRowView
    let model: AppModel
    @Bindable var servers: ServersModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                header

                if let err = servers.bannerError {
                    Label(err, systemImage: "exclamationmark.triangle.fill")
                        .font(.system(size: 12))
                        .foregroundStyle(StatusPalette.danger)
                }

                actionBanner

                Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 8) {
                    TechnicalValueRow(
                        label: server.isRemote ? "Endpoint" : "Command",
                        value: server.target
                    )
                    TechnicalValueRow(
                        label: "Namespace",
                        value: "\(server.namespace)__*"
                    )
                }

                Divider()

                ToolsTableSection(server: server, model: model, servers: servers)
            }
            .padding(24)
        }
    }

    private var header: some View {
        HStack(alignment: .top, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: server.name)
                    .font(.system(size: 22, weight: .semibold))
                HStack(spacing: 6) {
                    ServerStatusGlyph(state: server.state, size: 8)
                    Text(server.statusText)
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(statusColor)
                    if let team = server.team {
                        Text(verbatim: "· \(team) team")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                    }
                }
            }
            Spacer()
            if server.offered {
                Button("Turn On") {
                    Task { await servers.setEnabled(server.name, enabled: true, app: model) }
                }
                .buttonStyle(.borderedProminent)
            } else if server.team == nil {
                Button("Edit…") {
                    Task { await servers.openEditSheet(for: server.name, app: model) }
                }
                .buttonStyle(.bordered)
            }
            Menu {
                if server.state == .running || server.state == .failed {
                    Button("Restart Server") {
                        Task { await servers.restart(server.name, app: model) }
                    }
                }
                if !server.allSecrets.isEmpty && server.state != .needsSecret {
                    Button("Replace Secret…") {
                        servers.replacingSecretForServer = server.name
                    }
                }
                if server.oauth && server.state == .running {
                    Button("Sign Out") {
                        Task { await servers.signOut(server.name, app: model) }
                    }
                }
                Divider()
                Button(server.team == nil ? "Remove Server" : "Turn Off", role: .destructive) {
                    Task { await servers.removeServer(server.name, app: model) }
                }
            } label: {
                Image(systemName: "ellipsis.circle")
                    .font(.system(size: 14))
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .accessibilityLabel("Server actions")
        }
    }

    private var statusColor: Color {
        switch server.state {
        case .running: StatusPalette.running
        case .needsSecret, .needsSignIn, .starting: StatusPalette.attention
        case .failed: StatusPalette.danger
        case .idle, .offered, .off: .secondary
        }
    }

    @ViewBuilder
    private var actionBanner: some View {
        let secretsToShow: [SecretFieldView] = {
            if !server.missingSecrets.isEmpty { return server.missingSecrets }
            if servers.replacingSecretForServer == server.name { return server.allSecrets }
            return []
        }()

        if !secretsToShow.isEmpty {
            VStack(alignment: .leading, spacing: 12) {
                ForEach(secretsToShow, id: \.account) { secret in
                    SecretBannerRow(
                        secret: secret,
                        isReplacing: server.missingSecrets.isEmpty,
                        isWorking: servers.isWorking,
                        onSave: { value in
                            Task {
                                await servers.saveSecret(
                                    account: secret.account,
                                    secret: value,
                                    serverName: server.name,
                                    app: model
                                )
                            }
                        },
                        onCancelReplace: {
                            servers.replacingSecretForServer = nil
                        }
                    )
                }
            }
            .padding(14)
            .background(
                RoundedRectangle(cornerRadius: 8)
                    .fill(StatusPalette.attention.opacity(0.08))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 8)
                    .stroke(StatusPalette.attention.opacity(0.28), lineWidth: 1)
            )
        } else if server.state == .needsSignIn {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 3) {
                    Text("Sign in needed")
                        .font(.system(size: 13, weight: .semibold))
                    Text("\(server.name) authenticates in your browser and stores its OAuth token in Keychain.")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Button("Sign In in Browser…") {
                    Task { await servers.signIn(server.name, app: model) }
                }
                .buttonStyle(.borderedProminent)
                .disabled(servers.isWorking)
            }
            .padding(14)
            .background(RoundedRectangle(cornerRadius: 8).fill(StatusPalette.attention.opacity(0.08)))
            .overlay(RoundedRectangle(cornerRadius: 8).stroke(StatusPalette.attention.opacity(0.28), lineWidth: 1))
        } else if server.state == .failed {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 3) {
                    Text("Server failed to start")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(StatusPalette.danger)
                    if let reason = server.failureReason {
                        Text(verbatim: reason)
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                    }
                }
                Spacer()
                Button("Restart") {
                    Task { await servers.restart(server.name, app: model) }
                }
                .buttonStyle(.borderedProminent)
                .disabled(servers.isWorking)
            }
            .padding(14)
            .background(RoundedRectangle(cornerRadius: 8).fill(StatusPalette.danger.opacity(0.08)))
            .overlay(RoundedRectangle(cornerRadius: 8).stroke(StatusPalette.danger.opacity(0.28), lineWidth: 1))
        }
    }
}

private struct SecretBannerRow: View {
    let secret: SecretFieldView
    let isReplacing: Bool
    let isWorking: Bool
    let onSave: (String) -> Void
    let onCancelReplace: () -> Void

    @State private var value = ""
    @State private var revealed = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(isReplacing ? "Replace secret" : "Key required")
                    .font(.system(size: 13, weight: .semibold))
                Spacer()
                if isReplacing {
                    Button("Cancel", action: onCancelReplace)
                        .buttonStyle(.plain)
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                }
            }
            Text(verbatim: secret.prompt)
                .font(.system(size: 12))
                .foregroundStyle(.secondary)

            HStack(spacing: 8) {
                HStack(spacing: 4) {
                    Group {
                        if revealed {
                            TextField("Paste secret", text: $value)
                        } else {
                            SecureField("Paste secret", text: $value)
                        }
                    }
                    .textFieldStyle(.plain)
                    .font(.system(size: 12, design: .monospaced))
                    .onSubmit { submit() }

                    Button {
                        revealed.toggle()
                    } label: {
                        Image(systemName: revealed ? "eye.slash" : "eye")
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                    .help(revealed ? "Hide secret" : "Reveal secret")
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 5)
                .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 6))
                .overlay(RoundedRectangle(cornerRadius: 6).stroke(.separator, lineWidth: 1))
                .frame(maxWidth: 320)

                Button("Save Key", action: submit)
                    .buttonStyle(.borderedProminent)
                    .disabled(value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isWorking)
            }

            if let help = secret.help, let url = URL(string: help) {
                let host = url.host() ?? help
                Link("Get a token on \(host) ↗", destination: url)
                    .font(.system(size: 11.5))
            }
        }
    }

    private func submit() {
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        onSave(trimmed)
        value = ""
    }
}

extension ToolRowView: Identifiable {
    public var id: String { name }
}

extension ToolParameterView: Identifiable {
    public var id: String { name }
}

private extension ToolPolicyView {
    var label: String {
        switch self {
        case .allow: "Allow"
        case .ask: "Ask"
        case .deny: "Deny"
        }
    }

    var systemImage: String {
        switch self {
        case .allow: "checkmark.circle.fill"
        case .ask: "hand.raised.fill"
        case .deny: "nosign"
        }
    }

    var tint: Color {
        switch self {
        case .allow: StatusPalette.running
        case .ask: StatusPalette.attention
        case .deny: .secondary
        }
    }
}

private struct ToolsTableSection: View {
    let server: ServerRowView
    let model: AppModel
    @Bindable var servers: ServersModel

    @State private var sortOrder = [KeyPathComparator(\ToolRowView.name)]
    @State private var inspectedToolName: String?

    private var sortedTools: [ToolRowView] {
        server.tools.sorted(using: sortOrder)
    }

    private var inspectedTool: ToolRowView? {
        guard let inspectedToolName else { return nil }
        return server.tools.first { $0.name == inspectedToolName }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Text("Tools")
                    .font(.system(size: 13, weight: .semibold))
                Text("\(server.enabledToolCount) of \(server.totalToolCount) enabled")
                    .font(.system(size: 11.5))
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
                let askCount = server.tools.filter { $0.policy == .ask }.count
                if askCount > 0 {
                    Text("· \(askCount) ask")
                        .font(.system(size: 11.5))
                        .monospacedDigit()
                        .foregroundStyle(StatusPalette.attention)
                }
                if server.toolsNarrowedByFilter {
                    Text("· \(server.tools.count) matching filter")
                        .font(.system(size: 11.5))
                        .foregroundStyle(.secondary)
                }
                Spacer()
                if server.enabledToolCount < server.totalToolCount || askCount > 0 {
                    Button("Allow All") {
                        Task { await servers.allowAllTools(serverName: server.name, app: model) }
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                }
            }

            if server.tools.isEmpty {
                Text(
                    server.totalToolCount == 0
                        ? "Tools appear here once the server is running."
                        : "No tools match the current filter."
                )
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
                .padding(.vertical, 8)
            } else {
                Table(sortedTools, sortOrder: $sortOrder) {
                    TableColumn("Tool", value: \.name) { tool in
                        Button {
                            inspectedToolName = tool.name
                        } label: {
                            HStack(spacing: 5) {
                                Text(verbatim: tool.name)
                                    .font(.system(size: 12, design: .monospaced))
                                    .foregroundStyle(tool.policy == .deny ? .secondary : .primary)
                                    .lineLimit(1)
                                    .truncationMode(.tail)
                                Spacer(minLength: 4)
                                Image(systemName: "info.circle")
                                    .font(.system(size: 11))
                                    .foregroundStyle(.tertiary)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .help(tool.description ?? "Inspect \(tool.name)")
                    }
                    .width(min: 150, ideal: 200)

                    TableColumn("Access") { tool in
                        Text(tool.readOnly ? "Read" : "Write")
                            .font(.system(size: 11.5))
                            .foregroundStyle(tool.readOnly ? .secondary : StatusPalette.attention)
                    }
                    .width(56)

                    TableColumn("Namespace", value: \.namespacedName) { tool in
                        Text(verbatim: tool.namespacedName)
                            .font(.system(size: 11.5, design: .monospaced))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            .truncationMode(.middle)
                    }
                    .width(min: 150, ideal: 210)

                    TableColumn("Policy") { tool in
                        Menu {
                            ForEach([ToolPolicyView.allow, .ask, .deny], id: \.self) { option in
                                Button {
                                    Task {
                                        await servers.setToolPolicy(
                                            serverName: server.name,
                                            toolName: tool.name,
                                            policy: option,
                                            app: model
                                        )
                                    }
                                } label: {
                                    Label(option.label, systemImage: option.systemImage)
                                }
                            }
                        } label: {
                            HStack(spacing: 4) {
                                Image(systemName: tool.policy.systemImage)
                                    .font(.system(size: 10.5))
                                    .foregroundStyle(tool.policy.tint)
                                Text(tool.policy.label)
                                    .font(.system(size: 11.5))
                                    .foregroundStyle(tool.policy == .deny ? .secondary : .primary)
                            }
                        }
                        .menuStyle(.borderlessButton)
                        .fixedSize()
                    }
                    .width(76)
                }
                .tableStyle(.bordered(alternatesRowBackgrounds: true))
                .frame(minHeight: CGFloat(min(max(sortedTools.count, 3), 12)) * 28 + 32)
            }
        }
        .sheet(
            isPresented: Binding(
                get: { inspectedTool != nil },
                set: { if !$0 { inspectedToolName = nil } }
            )
        ) {
            if let tool = inspectedTool {
                ToolDetailSheet(
                    serverName: server.name,
                    tool: tool,
                    model: model,
                    servers: servers
                )
            }
        }
    }
}

private struct ToolDetailSheet: View {
    let serverName: String
    let tool: ToolRowView
    let model: AppModel
    @Bindable var servers: ServersModel
    @Environment(\.dismiss) private var dismiss
    @State private var showRawSchema = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            // Header
            HStack(alignment: .top, spacing: 12) {
                VStack(alignment: .leading, spacing: 4) {
                    Text(verbatim: tool.name)
                        .font(.system(size: 16, weight: .semibold, design: .monospaced))
                        .textSelection(.enabled)
                    HStack(spacing: 6) {
                        Text(verbatim: tool.namespacedName)
                            .font(.system(size: 11.5, design: .monospaced))
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                        Button {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(tool.namespacedName, forType: .string)
                            model.showToast("Copied \(tool.namespacedName)")
                        } label: {
                            Image(systemName: "doc.on.doc")
                                .font(.system(size: 10.5))
                        }
                        .buttonStyle(.plain)
                        .foregroundStyle(.secondary)
                        .help("Copy namespaced tool name")
                    }
                }
                Spacer()
                Button("Done") { dismiss() }
                    .keyboardShortcut(.cancelAction)
            }
            .padding(18)

            Divider()

            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    // Policy & annotations row
                    HStack(spacing: 10) {
                        Picker(
                            "Policy",
                            selection: Binding(
                                get: { tool.policy },
                                set: { next in
                                    Task {
                                        await servers.setToolPolicy(
                                            serverName: serverName,
                                            toolName: tool.name,
                                            policy: next,
                                            app: model
                                        )
                                    }
                                }
                            )
                        ) {
                            Text("Allow").tag(ToolPolicyView.allow)
                            Text("Ask").tag(ToolPolicyView.ask)
                            Text("Deny").tag(ToolPolicyView.deny)
                        }
                        .pickerStyle(.segmented)
                        .labelsHidden()
                        .frame(width: 210)

                        Spacer()

                        HStack(spacing: 6) {
                            ToolBadge(
                                text: tool.readOnly ? "Read-only" : "Write",
                                color: tool.readOnly ? .secondary : StatusPalette.attention
                            )
                            if tool.destructive == true {
                                ToolBadge(text: "Destructive", color: .red)
                            }
                            if tool.idempotent == true {
                                ToolBadge(text: "Idempotent", color: .secondary)
                            }
                            if tool.openWorld == true {
                                ToolBadge(text: "Open world", color: .secondary)
                            }
                        }
                    }

                    // Description
                    VStack(alignment: .leading, spacing: 6) {
                        Text("Description")
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundStyle(.secondary)
                        if let description = tool.description, !description.isEmpty {
                            Text(description)
                                .font(.system(size: 13))
                                .textSelection(.enabled)
                                .fixedSize(horizontal: false, vertical: true)
                        } else {
                            Text("This server did not provide a description for this tool.")
                                .font(.system(size: 12.5))
                                .foregroundStyle(.tertiary)
                        }
                    }

                    // Parameters
                    VStack(alignment: .leading, spacing: 8) {
                        Text("Parameters")
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundStyle(.secondary)
                        if tool.parameters.isEmpty {
                            Text("No parameters.")
                                .font(.system(size: 12.5))
                                .foregroundStyle(.tertiary)
                        } else {
                            VStack(alignment: .leading, spacing: 8) {
                                ForEach(tool.parameters) { param in
                                    VStack(alignment: .leading, spacing: 3) {
                                        HStack(spacing: 6) {
                                            Text(verbatim: param.name)
                                                .font(.system(size: 12, weight: .medium, design: .monospaced))
                                            Text(verbatim: param.typeLabel)
                                                .font(.system(size: 10.5, design: .monospaced))
                                                .padding(.horizontal, 5)
                                                .padding(.vertical, 1)
                                                .background(.quaternary, in: RoundedRectangle(cornerRadius: 4))
                                                .foregroundStyle(.secondary)
                                            if param.required {
                                                Text("required")
                                                    .font(.system(size: 10.5, weight: .medium))
                                                    .foregroundStyle(StatusPalette.attention)
                                            }
                                        }
                                        if let desc = param.description, !desc.isEmpty {
                                            Text(desc)
                                                .font(.system(size: 12))
                                                .foregroundStyle(.secondary)
                                                .fixedSize(horizontal: false, vertical: true)
                                        }
                                    }
                                    .padding(10)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .background(.quaternary.opacity(0.35), in: RoundedRectangle(cornerRadius: 6))
                                }
                            }
                        }
                    }

                    // Raw JSON Schema
                    DisclosureGroup("Input Schema (JSON)", isExpanded: $showRawSchema) {
                        Text(verbatim: tool.inputSchemaJson)
                            .font(.system(size: 11.5, design: .monospaced))
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(10)
                            .background(.quaternary.opacity(0.35), in: RoundedRectangle(cornerRadius: 6))
                            .padding(.top, 6)
                    }
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(.secondary)
                }
                .padding(18)
            }
        }
        .frame(width: 540, height: 480)
    }
}

private struct ToolBadge: View {
    let text: String
    let color: Color

    var body: some View {
        Text(text)
            .font(.system(size: 11, weight: .medium))
            .padding(.horizontal, 7)
            .padding(.vertical, 2)
            .background(color.opacity(0.14), in: Capsule())
            .foregroundStyle(color)
    }
}

struct PendingTeamDiffView: View {
    let pending: PendingTeamView
    let model: AppModel
    @Bindable var servers: ServersModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 10) {
                HStack(alignment: .top) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(pending.isNewSubscription ? "Subscribe to \(pending.name)" : "\(pending.name) Update")
                            .font(.system(size: 20, weight: .semibold))
                        HStack(spacing: 8) {
                            Text(verbatim: pending.url)
                                .font(.system(size: 12, design: .monospaced))
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                                .truncationMode(.middle)
                            Text("·")
                                .foregroundStyle(.tertiary)
                            if let since = pending.sinceShort {
                                Text(verbatim: "\(since) → \(pending.shortCommit)")
                                    .font(.system(size: 12, design: .monospaced))
                                    .foregroundStyle(.secondary)
                            } else {
                                Text(verbatim: pending.shortCommit)
                                    .font(.system(size: 12, design: .monospaced))
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                    Spacer()
                    Button("Dismiss") {
                        Task { await servers.dismissPendingTeam(pending.folder, app: model) }
                    }
                    .buttonStyle(.bordered)
                    Button("Accept Changes") {
                        Task { await servers.acceptPendingTeam(pending, app: model) }
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(servers.isWorking)
                }

                HStack(spacing: 10) {
                    Text("+\(pending.addedCount) added")
                        .foregroundStyle(StatusPalette.running)
                    Text("~\(pending.changedCount) changed")
                        .foregroundStyle(StatusPalette.attention)
                    Text("−\(pending.removedCount) removed")
                        .foregroundStyle(StatusPalette.danger)
                }
                .font(.system(size: 12, weight: .medium))
                .monospacedDigit()
            }
            .padding(20)

            Divider()

            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(pending.diffLines.enumerated()), id: \.offset) { _, line in
                        DiffCodeRow(line: line)
                    }
                }
                .padding(.vertical, 8)
            }
            .background(Color(nsColor: .textBackgroundColor))
        }
    }
}

private struct DiffCodeRow: View {
    let line: ManifestDiffLine

    var body: some View {
        HStack(spacing: 0) {
            Text(line.oldLine.map(String.init) ?? "")
                .frame(width: 34, alignment: .trailing)
                .foregroundStyle(.tertiary)
            Text(line.newLine.map(String.init) ?? "")
                .frame(width: 34, alignment: .trailing)
                .foregroundStyle(.tertiary)
                .padding(.trailing, 8)

            Text(prefixSymbol)
                .frame(width: 14, alignment: .center)
                .foregroundStyle(accentColor)

            Text(verbatim: line.text.isEmpty ? " " : line.text)
                .frame(maxWidth: .infinity, alignment: .leading)
                .foregroundStyle(line.kind == .context ? .secondary : .primary)

            if line.highlightsExecution {
                Text("exec")
                    .font(.system(size: 10, weight: .semibold, design: .monospaced))
                    .foregroundStyle(StatusPalette.attention)
                    .padding(.horizontal, 6)
            }
        }
        .font(.system(size: 12, design: .monospaced))
        .monospacedDigit()
        .padding(.vertical, 2)
        .padding(.horizontal, 10)
        .background(rowBackground)
    }

    private var prefixSymbol: String {
        switch line.kind {
        case .context: " "
        case .added: "+"
        case .removed: "−"
        }
    }

    private var accentColor: Color {
        switch line.kind {
        case .context: .secondary
        case .added: StatusPalette.running
        case .removed: StatusPalette.danger
        }
    }

    private var rowBackground: Color {
        switch line.kind {
        case .context: .clear
        case .added:
            line.highlightsExecution ? StatusPalette.attention.opacity(0.14) : StatusPalette.running.opacity(0.09)
        case .removed:
            StatusPalette.danger.opacity(0.09)
        }
    }
}
