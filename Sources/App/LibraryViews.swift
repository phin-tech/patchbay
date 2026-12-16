// Unified master-detail views for `Skills`, `Agents`, and `Instructions` (`docs/visual-design.md` §5.5):
// subtle amber shield dot on unapproved Findings, 65ch reading measure, interactive Client symlinks vs. read-only
// store readers, and line-grouped deduplicated `Read before using` audit callouts.

import AppKit
import SwiftUI

struct LibraryWorkspaceView: View {
    @Bindable var model: AppModel
    @Bindable var library: LibraryModel
    let kind: LibraryKind

    var body: some View {
        let items = library.items(for: kind)
        let selected = library.selectedItem(for: kind)

        MasterDetailSplit {
            LibraryListView(model: model, library: library, kind: kind, items: items)
        } detail: {
            if let item = selected {
                LibraryDetailView(item: item, model: model, library: library)
            } else {
                ContentUnavailableView(
                    model.filterText.isEmpty ? "No \(pluralTitle(kind)) Yet" : "No Matches",
                    systemImage: symbolName(kind),
                    description: Text(
                        model.filterText.isEmpty
                            ? "Install from a GitHub repository, git URL, or local folder."
                            : "Clear or adjust the toolbar filter."
                    )
                )
            }
        }
        .sheet(item: $library.activeSheet) { sheet in
            switch sheet {
            case .addSource(let sheetKind):
                AddLibrarySourceSheet(model: model, library: library, kind: sheetKind)
            case .updates(let sheetKind, let updates):
                LibraryUpdatesSheet(model: model, library: library, kind: sheetKind, updates: updates)
            }
        }
    }

    private func pluralTitle(_ kind: LibraryKind) -> String {
        switch kind {
        case .skill: "Skills"
        case .agent: "Agents"
        case .instruction: "Instructions"
        }
    }

    private func symbolName(_ kind: LibraryKind) -> String {
        switch kind {
        case .skill: "book.closed"
        case .agent: "person.crop.rectangle"
        case .instruction: "list.bullet.rectangle.portrait"
        }
    }
}

private struct LibraryListView: View {
    let model: AppModel
    @Bindable var library: LibraryModel
    let kind: LibraryKind
    let items: [LibraryItemView]

    var body: some View {
        let selectionBinding = Binding<String?>(
            get: { library.selectedItem(for: kind)?.id },
            set: { next in
                if let next { library.select(next, for: kind) }
            }
        )

        List(selection: selectionBinding) {
            ForEach(items, id: \.id) { item in
                HStack(spacing: 10) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: item.name)
                            .font(.system(size: 13, weight: .medium))
                            .lineLimit(1)
                        Text(verbatim: item.provenance)
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }

                    Spacer(minLength: 6)

                    if item.unapprovedFindingCount > 0 {
                        Image(systemName: "shield.fill")
                            .font(.system(size: 11))
                            .foregroundStyle(StatusPalette.attention)
                            .help("\(item.unapprovedFindingCount) lines flagged for review")
                    }
                }
                .padding(.vertical, 3)
                .tag(item.id)
                .contextMenu {
                    CommandMenuContent(spot: .library, context: CommandContext(model: model), rowMenu: true)
                }
            }
        }
        .listStyle(.inset)
    }
}

private struct LibraryDetailView: View {
    let item: LibraryItemView
    let model: AppModel
    @Bindable var library: LibraryModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                header

                if let err = library.bannerError {
                    Label(err, systemImage: "exclamationmark.triangle.fill")
                        .font(.system(size: 12))
                        .foregroundStyle(StatusPalette.danger)
                }

                if !item.description.isEmpty {
                    Text(verbatim: item.description)
                        .font(.system(size: 13))
                        .lineSpacing(4)
                        .frame(maxWidth: 520, alignment: .leading)
                }

                Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 8) {
                    GridRow(alignment: .firstTextBaseline) {
                        Text("Source")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                            .gridColumnAlignment(.trailing)
                        Text(verbatim: item.provenance)
                            .font(.system(size: 12))
                    }
                    if !item.path.isEmpty {
                        TechnicalValueRow(
                            label: "Path",
                            value: item.path,
                            revealPath: item.revealPath
                        )
                    }
                }

                if !item.findingGroups.isEmpty {
                    FindingsSection(item: item, model: model, library: library)
                }

                if item.kind == .skill {
                    SkillClientsSection(item: item, model: model, library: library)
                } else if !item.directReaderClients.isEmpty {
                    Divider()
                    VStack(alignment: .leading, spacing: 6) {
                        Text("Written To")
                            .font(.system(size: 13, weight: .semibold))
                        ForEach(item.directReaderClients, id: \.self) { path in
                            Text(verbatim: path)
                                .font(.system(size: 12, design: .monospaced))
                                .foregroundStyle(.secondary)
                                .textSelection(.enabled)
                        }
                    }
                }

                if !item.bodyPreview.isEmpty {
                    Divider()
                    VStack(alignment: .leading, spacing: 6) {
                        Text("Contents")
                            .font(.system(size: 13, weight: .semibold))
                        Text(verbatim: item.bodyPreview)
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                            .frame(maxWidth: 560, alignment: .leading)
                            .textSelection(.enabled)
                    }
                }
            }
            .padding(24)
        }
    }

    private var header: some View {
        HStack(alignment: .top, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: item.name)
                    .font(.system(size: 22, weight: .semibold))
                Text(verbatim: item.provenance)
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
            }
            Spacer()
            if item.canTakeOver {
                Button("Move to Shared Store") {
                    Task { await library.takeOverSkill(folder: item.folderOrKey, app: model) }
                }
                .buttonStyle(.borderedProminent)
                .disabled(library.isWorking)
            }
            Menu {
                if item.unapprovedFindingCount > 0 && item.contentHash != nil {
                    Button("Mark Reviewed") {
                        Task { await library.approveAudit(item: item, app: model) }
                    }
                } else if item.approved {
                    Button("Revoke Review") {
                        Task { await library.revokeAudit(item: item, app: model) }
                    }
                }
                if !item.revealPath.isEmpty {
                    Button("Reveal in Finder") {
                        if !Driver.isDriving {
                            NSWorkspace.shared.activateFileViewerSelecting([URL(filePath: item.revealPath)])
                        }
                    }
                }
                Divider()
                Button("Remove", role: .destructive) {
                    Task { await library.removeItem(item, force: false, app: model) }
                }
                if !item.managed {
                    Button("Force Remove", role: .destructive) {
                        Task { await library.removeItem(item, force: true, app: model) }
                    }
                }
            } label: {
                Image(systemName: "ellipsis.circle")
                    .font(.system(size: 14))
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .accessibilityLabel("Item actions")
        }
    }
}

private struct FindingsSection: View {
    let item: LibraryItemView
    let model: AppModel
    @Bindable var library: LibraryModel

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: item.approved ? "checkmark.shield.fill" : "exclamationmark.shield.fill")
                    .foregroundStyle(item.approved ? StatusPalette.running : StatusPalette.attention)
                Text(item.approved ? "Reviewed" : "Read before using")
                    .font(.system(size: 13, weight: .semibold))
                Spacer()
                if item.approved {
                    Button("Revoke Review") {
                        Task { await library.revokeAudit(item: item, app: model) }
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                } else if item.contentHash != nil {
                    Button("Mark Reviewed") {
                        Task { await library.approveAudit(item: item, app: model) }
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                }
            }

            ForEach(item.findingGroups, id: \.file) { group in
                VStack(alignment: .leading, spacing: 0) {
                    HStack {
                        Text(verbatim: "\(group.file) (\(group.spanLabel))")
                            .font(.system(size: 11.5, weight: .medium, design: .monospaced))
                            .foregroundStyle(.secondary)
                        Spacer()
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(Color(nsColor: .windowBackgroundColor))

                    Divider()

                    ForEach(Array(group.lines.enumerated()), id: \.offset) { _, line in
                        VStack(alignment: .leading, spacing: 3) {
                            HStack(alignment: .firstTextBaseline, spacing: 8) {
                                Text(line.lineNumber.map(String.init) ?? "—")
                                    .frame(width: 32, alignment: .trailing)
                                    .foregroundStyle(.tertiary)
                                    .monospacedDigit()
                                Text(verbatim: line.excerpt.isEmpty ? "(binary file)" : line.excerpt)
                                    .foregroundStyle(.primary)
                                    .textSelection(.enabled)
                            }
                            .font(.system(size: 12, design: .monospaced))

                            HStack(spacing: 6) {
                                Spacer().frame(width: 40)
                                Text(verbatim: "↳ \(line.rules.joined(separator: " · "))")
                                    .font(.system(size: 11.5, weight: .medium))
                                    .foregroundStyle(line.highSeverity ? StatusPalette.danger : StatusPalette.attention)
                            }
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                    }
                }
                .background(Color(nsColor: .textBackgroundColor))
                .clipShape(RoundedRectangle(cornerRadius: 6))
                .overlay(
                    RoundedRectangle(cornerRadius: 6)
                        .stroke(
                            item.approved ? Color.secondary.opacity(0.25) : StatusPalette.attention.opacity(0.45),
                            lineWidth: 1
                        )
                )
            }
        }
        .padding(14)
        .background(
            RoundedRectangle(cornerRadius: 8)
                .fill(item.approved ? Color.secondary.opacity(0.05) : StatusPalette.attention.opacity(0.07))
        )
    }
}

private struct SkillClientsSection: View {
    let item: LibraryItemView
    let model: AppModel
    @Bindable var library: LibraryModel

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Divider()
            Text("Clients")
                .font(.system(size: 13, weight: .semibold))

            if !item.editableClients.isEmpty {
                LazyVGrid(
                    columns: [GridItem(.adaptive(minimum: 150), spacing: 12)],
                    alignment: .leading,
                    spacing: 8
                ) {
                    ForEach(item.editableClients, id: \.slug) { client in
                        Toggle(
                            client.hasOwnCopy ? "\(client.name) (own copy)" : client.name,
                            isOn: Binding(
                                get: { client.linked },
                                set: { next in
                                    Task {
                                        await library.setSkillClientLinked(
                                            folder: item.folderOrKey,
                                            clientSlug: client.slug,
                                            linked: next,
                                            app: model
                                        )
                                    }
                                }
                            )
                        )
                        .disabled(client.hasOwnCopy)
                    }
                }
            }

            if !item.directReaderClients.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(item.directReaderClients, id: \.self) { note in
                        HStack(spacing: 6) {
                            Image(systemName: "checkmark")
                                .font(.system(size: 10, weight: .semibold))
                                .foregroundStyle(.secondary)
                            Text(verbatim: note)
                                .font(.system(size: 12))
                                .foregroundStyle(.secondary)
                        }
                    }
                }
                .padding(.top, 2)
            }
        }
    }
}

struct AddLibrarySourceSheet: View {
    let model: AppModel
    @Bindable var library: LibraryModel
    let kind: LibraryKind
    @Environment(\.dismiss) private var dismiss

    @State private var sourceInput = ""
    @State private var discovered: [DiscoveredSourceItemView] = []
    @State private var selected: Set<String> = []
    @State private var error: String?
    @State private var busy = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Add \(kindLabel(kind))")
                .font(.system(size: 15, weight: .semibold))

            HStack(spacing: 8) {
                TextField("owner/repo, git URL, or local path", text: $sourceInput)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { fetchSource() }
                Button("Fetch", action: fetchSource)
                    .buttonStyle(.bordered)
                    .disabled(sourceInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || busy)
            }

            if !discovered.isEmpty {
                List {
                    ForEach(discovered, id: \.name) { item in
                        Toggle(isOn: Binding(
                            get: { selected.contains(item.name) },
                            set: { on in
                                if on { selected.insert(item.name) } else { selected.remove(item.name) }
                            }
                        )) {
                            HStack {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(verbatim: item.name)
                                        .font(.system(size: 13, weight: .medium))
                                    if !item.description.isEmpty {
                                        Text(verbatim: item.description)
                                            .font(.system(size: 11))
                                            .foregroundStyle(.secondary)
                                            .lineLimit(1)
                                    }
                                }
                                Spacer()
                                if item.findingCount > 0 {
                                    Image(systemName: "shield.fill")
                                        .foregroundStyle(StatusPalette.attention)
                                }
                                if item.alreadyInstalled {
                                    Text("Installed")
                                        .font(.system(size: 11))
                                        .foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                }
                .listStyle(.inset)
            } else {
                Spacer()
            }

            if let error {
                Text(verbatim: error)
                    .font(.system(size: 12))
                    .foregroundStyle(StatusPalette.danger)
            }

            HStack {
                Spacer()
                Button("Cancel") { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Install Selected") { installSelected() }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(selected.isEmpty || busy)
            }
        }
        .padding(20)
        .frame(width: 520, height: 380)
    }

    private func fetchSource() {
        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                discovered = try await model.engine.previewLibrarySource(kind: kind, sourceInput: sourceInput)
                selected = Set(discovered.filter { !$0.alreadyInstalled }.map(\.name))
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    private func installSelected() {
        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                let msg = try await model.engine.installLibraryFromSource(
                    kind: kind,
                    sourceInput: sourceInput,
                    selectedNames: Array(selected).sorted()
                )
                await library.reload(using: model)
                await model.refreshOverview()
                model.showToast(msg)
                dismiss()
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    private func kindLabel(_ kind: LibraryKind) -> String {
        switch kind {
        case .skill: "Skills"
        case .agent: "Agents"
        case .instruction: "Instructions"
        }
    }
}

struct LibraryUpdatesSheet: View {
    let model: AppModel
    @Bindable var library: LibraryModel
    let kind: LibraryKind
    let updates: [LibraryUpdateView]
    @Environment(\.dismiss) private var dismiss

    @State private var selected: Set<String> = []
    @State private var error: String?
    @State private var busy = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Available Updates")
                .font(.system(size: 15, weight: .semibold))

            List {
                ForEach(updates, id: \.name) { update in
                    Toggle(isOn: Binding(
                        get: { selected.contains(update.name) },
                        set: { on in
                            if on { selected.insert(update.name) } else { selected.remove(update.name) }
                        }
                    )) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: update.name)
                                .font(.system(size: 13, weight: .medium))
                            Text(verbatim: "\(update.source) · \(update.summary)")
                                .font(.system(size: 11))
                                .foregroundStyle(.secondary)
                        }
                    }
                }
            }
            .listStyle(.inset)

            if let error {
                Text(verbatim: error)
                    .font(.system(size: 12))
                    .foregroundStyle(StatusPalette.danger)
            }

            HStack {
                Spacer()
                Button("Cancel") { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Apply Updates") { apply() }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(selected.isEmpty || busy)
            }
        }
        .padding(20)
        .frame(width: 500, height: 360)
        .onAppear {
            selected = Set(updates.map(\.name))
        }
    }

    private func apply() {
        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                let msg = try await model.engine.applyLibraryUpdates(
                    kind: kind,
                    selectedNames: Array(selected).sorted()
                )
                await library.reload(using: model)
                await model.refreshOverview()
                model.showToast(msg)
                dismiss()
            } catch {
                self.error = error.localizedDescription
            }
        }
    }
}
