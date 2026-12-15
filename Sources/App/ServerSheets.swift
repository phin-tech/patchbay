// Standard macOS Sheets for `Servers`: Add Server (Catalog + Paste Config or URL), Edit Server, Subscribe to a
// Team / LiteLLM, Import from Clients, and Export Servers.

import SwiftUI

struct AddServerSheet: View {
    let model: AppModel
    @Bindable var servers: ServersModel
    let initialTab: AddServerTab

    @Environment(\.dismiss) private var dismiss
    @State private var tab: AddServerTab = .catalog

    // Catalog tab state
    @State private var catalogQuery = ""
    @State private var selectedCategory = "all"
    @State private var categories: [CatalogCategoryView] = []
    @State private var catalogRows: [CatalogServerView] = []
    @State private var selectedCatalogId: String?
    @State private var paramValues: [String: String] = [:]
    @State private var installPairedSkills = true

    // Paste tab state
    @State private var pasteText = ""
    @State private var customName = ""
    @State private var previews: [PastedPreviewServer] = []
    @State private var pasteError: String?
    @State private var actionError: String?
    @State private var busy = false

    private var selectedCatalogServer: CatalogServerView? {
        catalogRows.first { $0.id == selectedCatalogId } ?? catalogRows.first
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("Add Server")
                    .font(.system(size: 15, weight: .semibold))
                Spacer()
                Picker("Method", selection: $tab) {
                    ForEach(AddServerTab.allCases) { mode in
                        Text(mode.rawValue).tag(mode)
                    }
                }
                .labelsHidden()
                .pickerStyle(.segmented)
                .frame(width: 260)
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 14)

            Divider()

            Group {
                switch tab {
                case .catalog: catalogBody
                case .paste: pasteBody
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)

            Divider()

            HStack {
                if let actionError {
                    Text(verbatim: actionError)
                        .font(.system(size: 12))
                        .foregroundStyle(StatusPalette.danger)
                        .lineLimit(2)
                }
                Spacer()
                Button("Cancel") { dismiss() }
                    .keyboardShortcut(.cancelAction)

                if tab == .catalog {
                    Button("Add Server") { addSelectedCatalogServer() }
                        .buttonStyle(.borderedProminent)
                        .keyboardShortcut(.defaultAction)
                        .disabled(selectedCatalogServer == nil || busy)
                } else {
                    Button("Add Server") { addPasted() }
                        .buttonStyle(.borderedProminent)
                        .keyboardShortcut(.defaultAction)
                        .disabled(previews.isEmpty || busy)
                }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 12)
        }
        .frame(width: 720, height: 480)
        .task {
            tab = initialTab
            categories = await model.engine.catalogCategories()
            await reloadCatalog()
        }
        .onChange(of: catalogQuery) { _, _ in
            Task { await reloadCatalog() }
        }
        .onChange(of: selectedCategory) { _, _ in
            Task { await reloadCatalog() }
        }
        .onChange(of: pasteText) { _, next in
            Task { await updatePastePreview(next) }
        }
    }

    private var catalogBody: some View {
        HStack(spacing: 0) {
            VStack(spacing: 8) {
                TextField("Search services (github, postgres, aws…)", text: $catalogQuery)
                    .textFieldStyle(.roundedBorder)
                    .padding(.horizontal, 12)
                    .padding(.top, 12)

                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(categories, id: \.id) { cat in
                            Button(cat.label) {
                                selectedCategory = cat.id
                            }
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                            .tint(selectedCategory == cat.id ? .accentColor : .secondary)
                        }
                    }
                    .padding(.horizontal, 12)
                }

                List(catalogRows, id: \.id, selection: $selectedCatalogId) { item in
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: item.name)
                                .font(.system(size: 13, weight: .medium))
                            Text(verbatim: item.summary)
                                .font(.system(size: 11))
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                        Spacer()
                        Text(item.alreadyAdded ? "Added" : item.badge)
                            .font(.system(size: 11))
                            .foregroundStyle(item.alreadyAdded ? StatusPalette.running : .secondary)
                    }
                    .tag(item.id)
                    .padding(.vertical, 2)
                }
                .listStyle(.inset)
            }
            .frame(width: 340)

            Divider()

            ScrollView {
                if let item = selectedCatalogServer {
                    VStack(alignment: .leading, spacing: 14) {
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(verbatim: item.serviceName)
                                    .font(.system(size: 11.5, weight: .medium))
                                    .foregroundStyle(.secondary)
                                Text(verbatim: item.name)
                                    .font(.system(size: 17, weight: .semibold))
                            }
                            Spacer()
                            Text(item.badge)
                                .font(.system(size: 11.5, weight: .medium))
                                .foregroundStyle(.secondary)
                        }

                        Text(verbatim: item.summary)
                            .font(.system(size: 13))
                            .foregroundStyle(.secondary)

                        if !item.params.isEmpty {
                            VStack(alignment: .leading, spacing: 10) {
                                Text("Parameters")
                                    .font(.system(size: 12, weight: .semibold))
                                ForEach(item.params, id: \.key) { param in
                                    VStack(alignment: .leading, spacing: 4) {
                                        Text(param.required ? "\(param.label) *" : param.label)
                                            .font(.system(size: 12))
                                        TextField(
                                            param.placeholder.isEmpty ? param.defaultValue : param.placeholder,
                                            text: Binding(
                                                get: { paramValues[param.key] ?? param.defaultValue },
                                                set: { paramValues[param.key] = $0 }
                                            )
                                        )
                                        .textFieldStyle(.roundedBorder)
                                        if !param.hint.isEmpty {
                                            Text(verbatim: param.hint)
                                                .font(.system(size: 11))
                                                .foregroundStyle(.secondary)
                                        }
                                    }
                                }
                            }
                        }

                        if !item.pairedSkills.isEmpty {
                            Toggle("Install paired agent skills", isOn: $installPairedSkills)
                                .font(.system(size: 12.5))
                        }
                    }
                    .padding(18)
                } else {
                    ContentUnavailableView("No Matching Services", systemImage: "magnifyingglass")
                        .padding(24)
                }
            }
        }
    }

    private var pasteBody: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Paste a README JSON block (`mcpServers`), a command (`npx …` or `claude mcp add …`), a remote MCP URL, or TOML.")
                .font(.system(size: 12))
                .foregroundStyle(.secondary)

            TextEditor(text: $pasteText)
                .font(.system(size: 12, design: .monospaced))
                .frame(height: 150)
                .overlay(RoundedRectangle(cornerRadius: 6).stroke(.separator, lineWidth: 1))

            if previews.count == 1 {
                HStack(spacing: 8) {
                    Text("Name")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                    TextField(previews[0].name, text: $customName)
                        .textFieldStyle(.roundedBorder)
                        .frame(width: 220)
                }
            }

            if let pasteError {
                Text(verbatim: pasteError)
                    .font(.system(size: 12))
                    .foregroundStyle(StatusPalette.danger)
            } else if !previews.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Preview (\(previews.count) \(previews.count == 1 ? "server" : "servers"))")
                        .font(.system(size: 12, weight: .semibold))
                    ScrollView {
                        VStack(alignment: .leading, spacing: 8) {
                            ForEach(previews, id: \.name) { item in
                                VStack(alignment: .leading, spacing: 4) {
                                    Text(verbatim: "\(item.name) — \(item.summary)")
                                        .font(.system(size: 12, weight: .medium))
                                    if !item.secrets.isEmpty {
                                        Text("Secrets: \(item.secrets.map(\.name).joined(separator: ", "))")
                                            .font(.system(size: 11.5))
                                            .foregroundStyle(StatusPalette.attention)
                                    }
                                    Text(verbatim: item.tomlPreview)
                                        .font(.system(size: 11, design: .monospaced))
                                        .foregroundStyle(.secondary)
                                }
                                .padding(8)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 6))
                            }
                        }
                    }
                }
            }
            Spacer(minLength: 0)
        }
        .padding(18)
    }

    private func reloadCatalog() async {
        let rows = await model.engine.listCatalog(
            query: catalogQuery,
            categoryId: selectedCategory == "all" ? nil : selectedCategory
        )
        catalogRows = rows
        if selectedCatalogId == nil || !rows.contains(where: { $0.id == selectedCatalogId }) {
            selectedCatalogId = rows.first?.id
        }
    }

    private func updatePastePreview(_ text: String) async {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            previews = []
            pasteError = nil
            return
        }
        do {
            previews = try await model.engine.previewPasteServers(text: trimmed)
            pasteError = nil
        } catch {
            previews = []
            pasteError = error.localizedDescription
        }
    }

    private func addSelectedCatalogServer() {
        guard let item = selectedCatalogServer else { return }
        busy = true
        actionError = nil
        let inputs = item.params.map { param in
            CatalogParamInput(key: param.key, value: paramValues[param.key] ?? param.defaultValue)
        }
        Task {
            defer { busy = false }
            do {
                let added = try await model.engine.addCatalogServer(
                    serverId: item.id,
                    params: inputs,
                    installPairedSkills: installPairedSkills
                )
                servers.selectedName = added
                servers.reviewingTeamFolder = nil
                await servers.reload(using: model)
                await model.refreshOverview()
                model.showToast("Added \(added)")
                dismiss()
            } catch {
                actionError = error.localizedDescription
            }
        }
    }

    private func addPasted() {
        busy = true
        actionError = nil
        let overrideName = customName.trimmingCharacters(in: .whitespacesAndNewlines)
        Task {
            defer { busy = false }
            do {
                let added = try await model.engine.addPastedServers(
                    text: pasteText,
                    overrideName: overrideName.isEmpty ? nil : overrideName
                )
                if let first = added.first {
                    servers.selectedName = first
                    servers.reviewingTeamFolder = nil
                }
                await servers.reload(using: model)
                await model.refreshOverview()
                model.showToast("Added \(added.joined(separator: ", "))")
                dismiss()
            } catch {
                actionError = error.localizedDescription
            }
        }
    }
}

struct EditServerSheet: View {
    let model: AppModel
    @Bindable var servers: ServersModel
    let initialForm: ServerEditFormView

    @Environment(\.dismiss) private var dismiss
    @State private var form: ServerEditFormView
    @State private var error: String?
    @State private var busy = false

    init(model: AppModel, servers: ServersModel, initialForm: ServerEditFormView) {
        self.model = model
        self.servers = servers
        self.initialForm = initialForm
        _form = State(initialValue: initialForm)
    }

    var body: some View {
        VStack(spacing: 0) {
            Form {
                Section("Server") {
                    TextField("Name", text: $form.name)
                    Picker("Type", selection: $form.isUrl) {
                        Text("Command").tag(false)
                        Text("Remote URL").tag(true)
                    }
                    .pickerStyle(.segmented)
                }

                if form.isUrl {
                    Section("Endpoint") {
                        TextField("URL", text: $form.url)
                        Toggle("Sign in with OAuth in browser", isOn: $form.signIn)
                    }
                } else {
                    Section("Launch") {
                        TextField("Command", text: $form.command)
                        VStack(alignment: .leading, spacing: 4) {
                            Text("Arguments (one per line)")
                                .font(.system(size: 12))
                                .foregroundStyle(.secondary)
                            TextEditor(text: $form.argsLines)
                                .font(.system(size: 12, design: .monospaced))
                                .frame(height: 70)
                        }
                        TextField("Working directory", text: $form.cwd)
                    }
                }

                Section(form.isUrl ? "Headers" : "Environment") {
                    ForEach(Array(form.pairs.indices), id: \.self) { idx in
                        HStack {
                            TextField("Key", text: $form.pairs[idx].key)
                                .frame(width: 150)
                            TextField("Value", text: $form.pairs[idx].value)
                            Button {
                                form.pairs.remove(at: idx)
                            } label: {
                                Image(systemName: "minus.circle")
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    Button("Add Row") {
                        form.pairs.append(ServerKeyValueRow(key: "", value: ""))
                    }
                }
            }
            .formStyle(.grouped)

            Divider()

            HStack {
                if let error {
                    Text(verbatim: error)
                        .font(.system(size: 12))
                        .foregroundStyle(StatusPalette.danger)
                }
                Spacer()
                Button("Cancel") { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Save") { save() }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(busy)
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 12)
        }
        .frame(width: 540, height: 480)
    }

    private func save() {
        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                let savedName = try await model.engine.saveServerEditForm(
                    originalName: initialForm.name,
                    form: form
                )
                servers.selectedName = savedName
                await servers.reload(using: model)
                await model.refreshOverview()
                model.showToast("Saved \(savedName)")
                dismiss()
            } catch {
                self.error = error.localizedDescription
            }
        }
    }
}

struct SubscribeTeamSheet: View {
    let model: AppModel
    @Bindable var servers: ServersModel
    @Environment(\.dismiss) private var dismiss

    @State private var url = ""
    @State private var branch = ""
    @State private var customName = ""
    @State private var error: String?
    @State private var busy = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Subscribe to a Team")
                .font(.system(size: 15, weight: .semibold))
            Text("Fetch a team git repository's patchbay.toml for review before accepting it into your gateway.")
                .font(.system(size: 12))
                .foregroundStyle(.secondary)

            TextField("Repository URL (owner/repo or https://…)", text: $url)
                .textFieldStyle(.roundedBorder)
            TextField("Branch or tag (optional)", text: $branch)
                .textFieldStyle(.roundedBorder)
            TextField("Folder name override (optional)", text: $customName)
                .textFieldStyle(.roundedBorder)

            if let error {
                Text(verbatim: error)
                    .font(.system(size: 12))
                    .foregroundStyle(StatusPalette.danger)
            }

            HStack {
                Spacer()
                Button("Cancel") { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Fetch & Review") { fetchPreview() }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(url.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || busy)
            }
        }
        .padding(20)
        .frame(width: 460)
    }

    private func fetchPreview() {
        busy = true
        error = nil
        let b = branch.trimmingCharacters(in: .whitespacesAndNewlines)
        let n = customName.trimmingCharacters(in: .whitespacesAndNewlines)
        Task {
            defer { busy = false }
            do {
                let preview = try await model.engine.previewTeamSubscription(
                    url: url,
                    branch: b.isEmpty ? nil : b,
                    customName: n.isEmpty ? nil : n
                )
                if !servers.pendingTeams.contains(where: { $0.folder == preview.folder }) {
                    servers.pendingTeams.insert(preview, at: 0)
                }
                servers.openPendingReview(preview.folder)
                dismiss()
            } catch {
                self.error = error.localizedDescription
            }
        }
    }
}

struct SubscribeLiteLlmSheet: View {
    let model: AppModel
    @Bindable var servers: ServersModel
    @Environment(\.dismiss) private var dismiss

    @State private var url = ""
    @State private var name = "LiteLLM"
    @State private var apiKey = ""
    @State private var error: String?
    @State private var busy = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Subscribe to LiteLLM")
                .font(.system(size: 15, weight: .semibold))
            TextField("Proxy URL (https://…)", text: $url)
                .textFieldStyle(.roundedBorder)
            TextField("Team Name", text: $name)
                .textFieldStyle(.roundedBorder)
            SecureField("LiteLLM API Key (sk-…)", text: $apiKey)
                .textFieldStyle(.roundedBorder)

            if let error {
                Text(verbatim: error)
                    .font(.system(size: 12))
                    .foregroundStyle(StatusPalette.danger)
            }

            HStack {
                Spacer()
                Button("Cancel") { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Fetch & Review") { fetchPreview() }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(url.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || apiKey.isEmpty || busy)
            }
        }
        .padding(20)
        .frame(width: 440)
    }

    private func fetchPreview() {
        busy = true
        error = nil
        let n = name.trimmingCharacters(in: .whitespacesAndNewlines)
        Task {
            defer { busy = false }
            do {
                let preview = try await model.engine.previewLiteLlmSubscription(
                    url: url,
                    customName: n.isEmpty ? nil : n,
                    apiKey: apiKey
                )
                if !servers.pendingTeams.contains(where: { $0.folder == preview.folder }) {
                    servers.pendingTeams.insert(preview, at: 0)
                }
                servers.openPendingReview(preview.folder)
                dismiss()
            } catch {
                self.error = error.localizedDescription
            }
        }
    }
}

struct ImportServersSheet: View {
    let model: AppModel
    @Bindable var servers: ServersModel
    let gathered: GatheredClientImportsView
    @Environment(\.dismiss) private var dismiss

    @State private var selected: Set<String> = []
    @State private var removeFromClients = true
    @State private var error: String?
    @State private var busy = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Import from Your Clients")
                .font(.system(size: 15, weight: .semibold))

            if gathered.candidates.isEmpty {
                ContentUnavailableView(
                    "Nothing to Import",
                    systemImage: "checkmark.circle",
                    description: Text("Your AI client configs don't have any extra servers outside Patchbay.")
                )
            } else {
                List {
                    ForEach(gathered.candidates, id: \.name) { candidate in
                        Toggle(isOn: Binding(
                            get: { selected.contains(candidate.name) },
                            set: { on in
                                if on { selected.insert(candidate.name) } else { selected.remove(candidate.name) }
                            }
                        )) {
                            VStack(alignment: .leading, spacing: 2) {
                                HStack {
                                    Text(verbatim: candidate.name)
                                        .font(.system(size: 13, weight: .medium))
                                    if let existing = candidate.alreadyInPatchbay {
                                        Text("Already in Patchbay as \(existing)")
                                            .font(.system(size: 11))
                                            .foregroundStyle(.secondary)
                                    }
                                }
                                if let v = candidate.versions.first {
                                    Text(verbatim: "\(v.target) · \(v.originsLabel)")
                                        .font(.system(size: 11))
                                        .foregroundStyle(.secondary)
                                        .lineLimit(1)
                                }
                            }
                        }
                    }
                }
                .listStyle(.inset)
            }

            Toggle("Remove imported servers from original client configs (with backup)", isOn: $removeFromClients)
                .font(.system(size: 12))

            if let error {
                Text(verbatim: error)
                    .font(.system(size: 12))
                    .foregroundStyle(StatusPalette.danger)
            }

            HStack {
                Spacer()
                Button("Cancel") { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Import Selected") { apply() }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(selected.isEmpty || busy)
            }
        }
        .padding(20)
        .frame(width: 560, height: 420)
        .onAppear {
            selected = Set(gathered.candidates.map(\.name))
        }
    }

    private func apply() {
        busy = true
        error = nil
        let selections = gathered.candidates
            .filter { selected.contains($0.name) }
            .map { ClientImportSelection(name: $0.name, versionIndex: 0) }
        Task {
            defer { busy = false }
            do {
                let message = try await model.engine.applyClientImports(
                    selections: selections,
                    removeFromClients: removeFromClients
                )
                await servers.reload(using: model)
                await model.refreshOverview()
                model.showToast(message)
                dismiss()
            } catch {
                self.error = error.localizedDescription
            }
        }
    }
}

struct ExportServersSheet: View {
    let model: AppModel
    @Bindable var servers: ServersModel
    @Environment(\.dismiss) private var dismiss

    @State private var selected: Set<String> = []
    @State private var teamName = ""
    @State private var exported = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Export Servers as Team Manifest")
                .font(.system(size: 15, weight: .semibold))
            TextField("Team name (optional)", text: $teamName)
                .textFieldStyle(.roundedBorder)

            HStack(spacing: 12) {
                List {
                    ForEach(servers.rows.filter { $0.team == nil }, id: \.name) { row in
                        Toggle(row.name, isOn: Binding(
                            get: { selected.contains(row.name) },
                            set: { on in
                                if on { selected.insert(row.name) } else { selected.remove(row.name) }
                                refreshExport()
                            }
                        ))
                    }
                }
                .listStyle(.inset)
                .frame(width: 190)

                TextEditor(text: .constant(exported))
                    .font(.system(size: 11.5, design: .monospaced))
                    .overlay(RoundedRectangle(cornerRadius: 6).stroke(.separator, lineWidth: 1))
            }

            HStack {
                Spacer()
                Button("Close") { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Copy TOML") {
                    copyToPasteboard(exported)
                    model.showToast("Copied team manifest TOML")
                    dismiss()
                }
                .buttonStyle(.borderedProminent)
                .disabled(exported.isEmpty)
            }
        }
        .padding(20)
        .frame(width: 600, height: 420)
        .onAppear {
            selected = Set(servers.rows.filter { $0.team == nil }.map(\.name))
            refreshExport()
        }
        .onChange(of: teamName) { _, _ in refreshExport() }
    }

    private func refreshExport() {
        let names = Array(selected).sorted()
        let team = teamName.trimmingCharacters(in: .whitespacesAndNewlines)
        Task {
            exported = (try? await model.engine.exportServersToml(
                names: names,
                teamName: team.isEmpty ? nil : team
            )) ?? ""
        }
    }
}
