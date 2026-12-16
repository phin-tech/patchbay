// Master-detail views for `Herdr` (mods & layouts): grouped Mods and Layouts list, static capabilities,
// structural validation, line-grouped `Read before using` audit callouts, on-demand `herdr-app check`,
// and Add / Updates sheets.

import AppKit
import SwiftUI

struct HerdrWorkspaceView: View {
    @Bindable var model: AppModel
    @Bindable var herdr: HerdrModel

    var body: some View {
        MasterDetailSplit {
            HerdrListView(model: model, herdr: herdr)
        } detail: {
            if let item = herdr.selectedItem {
                HerdrDetailView(item: item, model: model, herdr: herdr)
            } else {
                ContentUnavailableView {
                    Label(
                        model.filterText.isEmpty ? "No Herdr Mods or Layouts Yet" : "No Matches",
                        systemImage: "square.grid.2x2"
                    )
                } description: {
                    Text(
                        model.filterText.isEmpty
                            ? "Install Patchbay's own Herdr mod, or add mods and layouts from GitHub, herdr.dev, a git URL, or a local folder."
                            : "Clear or adjust the toolbar filter."
                    )
                } actions: {
                    if model.filterText.isEmpty {
                        Button("Install Patchbay Herdr Mod") {
                            Task { await herdr.installPatchbayMod(app: model) }
                        }
                        .buttonStyle(.borderedProminent)
                        .disabled(herdr.isWorking)
                    }
                }
            }
        }
        .sheet(item: $herdr.activeSheet) { sheet in
            switch sheet {
            case .addSource:
                AddHerdrSourceSheet(model: model, herdr: herdr)
            case .updates(let updates):
                HerdrUpdatesSheet(model: model, herdr: herdr, updates: updates)
            }
        }
    }
}

private struct HerdrListView: View {
    let model: AppModel
    @Bindable var herdr: HerdrModel

    var body: some View {
        let selectionBinding = Binding<String?>(
            get: { herdr.selectedItem?.id },
            set: { next in
                if let next { herdr.select(next) }
            }
        )

        List(selection: selectionBinding) {
            if !herdr.mods.isEmpty {
                Section("Mods") {
                    ForEach(herdr.mods, id: \.id) { item in
                        HerdrListRow(item: item, model: model)
                    }
                }
            }
            if !herdr.layouts.isEmpty {
                Section("Layouts") {
                    ForEach(herdr.layouts, id: \.id) { item in
                        HerdrListRow(item: item, model: model)
                    }
                }
            }
        }
        .listStyle(.inset)
    }
}

private struct HerdrListRow: View {
    let item: HerdrItemView
    let model: AppModel

    var body: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: item.name)
                    .font(.system(size: 13, weight: .medium))
                    .lineLimit(1)
                Text(verbatim: item.edited ? "\(item.provenance) · Edited" : item.provenance)
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }

            Spacer(minLength: 6)

            if item.hasValidationErrors {
                Image(systemName: "exclamationmark.triangle.fill")
                    .font(.system(size: 11))
                    .foregroundStyle(StatusPalette.danger)
                    .help("Structural validation errors")
            } else if item.unapprovedWarningCount > 0 {
                Image(systemName: "shield.fill")
                    .font(.system(size: 11))
                    .foregroundStyle(StatusPalette.attention)
                    .help("\(item.unapprovedWarningCount) findings flagged for review")
            }
        }
        .padding(.vertical, 3)
        .tag(item.id)
        .contextMenu {
            CommandMenuContent(spot: .herdr, context: CommandContext(model: model), rowMenu: true)
        }
    }
}

private struct HerdrDetailView: View {
    let item: HerdrItemView
    let model: AppModel
    @Bindable var herdr: HerdrModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                header

                if let err = herdr.bannerError {
                    Label(err, systemImage: "exclamationmark.triangle.fill")
                        .font(.system(size: 12))
                        .foregroundStyle(StatusPalette.danger)
                }

                metadataGrid

                if !item.validationIssues.isEmpty {
                    HerdrValidationSection(issues: item.validationIssues)
                }

                if item.kind == .mod, let outcome = herdr.checkOutcomes[item.name] {
                    HerdrCheckResultSection(outcome: outcome)
                }

                if !item.findingGroups.isEmpty {
                    HerdrFindingsSection(item: item, model: model, herdr: herdr)
                }

                if !item.bodyPreview.isEmpty {
                    Divider()
                    VStack(alignment: .leading, spacing: 6) {
                        Text("Contents")
                            .font(.system(size: 13, weight: .semibold))
                        Text(verbatim: item.bodyPreview)
                            .font(.system(size: 12, design: .monospaced))
                            .foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity, alignment: .leading)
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
                Text(verbatim: subtitleText)
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
            }
            Spacer()
            if item.kind == .mod {
                Button("Run Check") {
                    Task { await herdr.verifyMod(name: item.name, app: model) }
                }
                .buttonStyle(.bordered)
                .disabled(herdr.isWorking)
                .help("Runs herdr-app check on this installed mod (executes init())")
            }
            Menu {
                if item.unapprovedWarningCount > 0 && item.contentHash != nil {
                    Button("Mark Reviewed") {
                        Task { await herdr.approveAudit(item: item, app: model) }
                    }
                } else if item.approved {
                    Button("Revoke Review") {
                        Task { await herdr.revokeAudit(item: item, app: model) }
                    }
                }
                if !item.revealPath.isEmpty {
                    Button("Reveal in Finder") {
                        if !Driver.isDriving {
                            NSWorkspace.shared.activateFileViewerSelecting([URL(filePath: item.revealPath)])
                        }
                    }
                }
                if item.keeper == .managed {
                    Divider()
                    Button("Remove", role: .destructive) {
                        Task { await herdr.removeItem(item, app: model) }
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

    private var subtitleText: String {
        let kindWord = item.kind == .mod ? "Mod" : "Layout"
        let base = "\(kindWord) · \(item.provenance)"
        return item.edited ? "\(base) · Locally edited" : base
    }

    private var metadataGrid: some View {
        Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 8) {
            GridRow(alignment: .firstTextBaseline) {
                Text("Source")
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .gridColumnAlignment(.trailing)
                Text(verbatim: item.commit.map { "\(item.provenance) (\($0))" } ?? item.provenance)
                    .font(.system(size: 12))
            }
            if !item.path.isEmpty {
                TechnicalValueRow(
                    label: "Path",
                    value: item.path,
                    revealPath: item.revealPath
                )
            }
            if let placement = placementSummary {
                GridRow(alignment: .firstTextBaseline) {
                    Text("Placement")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .gridColumnAlignment(.trailing)
                    Text(verbatim: placement)
                        .font(.system(size: 12))
                }
            }
            if !item.capabilities.isEmpty {
                GridRow(alignment: .firstTextBaseline) {
                    Text("Capabilities")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .gridColumnAlignment(.trailing)
                    Text(verbatim: item.capabilities.joined(separator: " · "))
                        .font(.system(size: 12))
                }
            }
            if !item.referencedMods.isEmpty {
                GridRow(alignment: .firstTextBaseline) {
                    Text("Uses mods")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .gridColumnAlignment(.trailing)
                    Text(verbatim: item.referencedMods.joined(separator: ", "))
                        .font(.system(size: 12, design: .monospaced))
                }
            }
        }
    }

    private var placementSummary: String? {
        guard item.kind == .mod else { return nil }
        var parts: [String] = []
        if let place = item.place { parts.append(place) }
        if let size = item.size { parts.append("\(size)px") }
        if item.focusable { parts.append("focusable") }
        if item.hasLinkHandler { parts.append("link handler") }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }
}

private struct HerdrValidationSection: View {
    let issues: [HerdrValidationIssueView]

    var body: some View {
        let hasError = issues.contains(where: \.isError)
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Image(systemName: hasError ? "exclamationmark.triangle.fill" : "exclamationmark.circle.fill")
                    .foregroundStyle(hasError ? StatusPalette.danger : StatusPalette.attention)
                Text("Validation")
                    .font(.system(size: 13, weight: .semibold))
            }
            ForEach(Array(issues.enumerated()), id: \.offset) { _, issue in
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text(issue.isError ? "Error" : "Warning")
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(issue.isError ? StatusPalette.danger : StatusPalette.attention)
                        .frame(width: 48, alignment: .leading)
                    Text(verbatim: issue.message)
                        .font(.system(size: 12))
                        .foregroundStyle(.primary)
                }
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 8)
                .fill((hasError ? StatusPalette.danger : StatusPalette.attention).opacity(0.08))
        )
    }
}

private struct HerdrCheckResultSection: View {
    let outcome: HerdrCheckOutcomeView

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                Image(systemName: outcome.passed ? "checkmark.circle.fill" : "xmark.circle.fill")
                    .foregroundStyle(outcome.passed ? StatusPalette.running : StatusPalette.danger)
                Text(outcome.passed ? "herdr-app check passed" : "herdr-app check failed")
                    .font(.system(size: 13, weight: .semibold))
                if let code = outcome.exitCode {
                    Text("exit \(code)")
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundStyle(.secondary)
                }
            }
            if !outcome.stdout.isEmpty {
                Text(verbatim: outcome.stdout)
                    .font(.system(size: 11.5, design: .monospaced))
                    .foregroundStyle(.primary)
                    .textSelection(.enabled)
            }
            if !outcome.stderr.isEmpty {
                Text(verbatim: outcome.stderr)
                    .font(.system(size: 11.5, design: .monospaced))
                    .foregroundStyle(StatusPalette.danger)
                    .textSelection(.enabled)
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 8)
                .fill((outcome.passed ? StatusPalette.running : StatusPalette.danger).opacity(0.07))
        )
    }
}

private struct HerdrFindingsSection: View {
    let item: HerdrItemView
    let model: AppModel
    @Bindable var herdr: HerdrModel

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: item.approved ? "checkmark.shield.fill" : "exclamationmark.shield.fill")
                    .foregroundStyle(item.approved ? StatusPalette.running : StatusPalette.attention)
                Text(item.approved ? "Reviewed" : "Read before using")
                    .font(.system(size: 13, weight: .semibold))
                Spacer()
                if item.keeper != .shipped {
                    if item.approved {
                        Button("Revoke Review") {
                            Task { await herdr.revokeAudit(item: item, app: model) }
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                    } else if item.contentHash != nil {
                        Button("Mark Reviewed") {
                            Task { await herdr.approveAudit(item: item, app: model) }
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)
                    }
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
                                Text(verbatim: line.excerpt.isEmpty ? "(bundled file)" : line.excerpt)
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

struct AddHerdrSourceSheet: View {
    let model: AppModel
    @Bindable var herdr: HerdrModel
    @Environment(\.dismiss) private var dismiss

    @State private var sourceInput = ""
    @State private var discovered: [HerdrDiscoveredItemView] = []
    @State private var selected: Set<String> = []
    @State private var mergeKeys = false
    @State private var error: String?
    @State private var busy = false

    private var anyKeys: Bool {
        discovered.contains { $0.keysToAdd > 0 || $0.keysConflicts > 0 }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Add Herdr Mods or Layouts")
                .font(.system(size: 15, weight: .semibold))

            HStack(spacing: 8) {
                TextField("owner/repo, herdr.dev/mods/owner/repo, git URL, or local path", text: $sourceInput)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { fetchSource() }
                Button("Fetch", action: fetchSource)
                    .buttonStyle(.bordered)
                    .disabled(sourceInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || busy)
            }

            if !discovered.isEmpty {
                List {
                    ForEach(discovered, id: \.id) { item in
                        Toggle(isOn: Binding(
                            get: { selected.contains(item.id) },
                            set: { on in
                                if on { selected.insert(item.id) } else { selected.remove(item.id) }
                            }
                        )) {
                            HStack {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(verbatim: "\(item.name) (\(item.kind == .mod ? "mod" : "layout"))")
                                        .font(.system(size: 13, weight: .medium))
                                    if !item.capabilities.isEmpty {
                                        Text(verbatim: item.capabilities.joined(separator: " · "))
                                            .font(.system(size: 11))
                                            .foregroundStyle(.secondary)
                                            .lineLimit(1)
                                    } else if !item.referencedMods.isEmpty {
                                        Text(verbatim: "Uses: \(item.referencedMods.joined(separator: ", "))")
                                            .font(.system(size: 11))
                                            .foregroundStyle(.secondary)
                                            .lineLimit(1)
                                    }
                                }
                                Spacer()
                                if item.validationErrorCount > 0 {
                                    Image(systemName: "exclamationmark.triangle.fill")
                                        .foregroundStyle(StatusPalette.danger)
                                } else if item.warningCount > 0 {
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

                if anyKeys {
                    Toggle("Merge non-conflicting bindings into keys.json", isOn: $mergeKeys)
                        .font(.system(size: 12))
                }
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
        .frame(width: 540, height: 400)
    }

    private func fetchSource() {
        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                discovered = try await model.engine.previewHerdrSource(sourceInput: sourceInput)
                selected = Set(discovered.filter { !$0.alreadyInstalled }.map(\.id))
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    private func installSelected() {
        busy = true
        error = nil
        let modNames = discovered.filter { $0.kind == .mod && selected.contains($0.id) }.map(\.name)
        let layoutNames = discovered.filter { $0.kind == .layout && selected.contains($0.id) }.map(\.name)
        Task {
            defer { busy = false }
            do {
                let msg = try await model.engine.installHerdrFromSource(
                    sourceInput: sourceInput,
                    modNames: modNames,
                    layoutNames: layoutNames,
                    mergeKeys: mergeKeys
                )
                await herdr.reload(using: model)
                await model.refreshOverview()
                model.showToast(msg)
                dismiss()
            } catch {
                self.error = error.localizedDescription
            }
        }
    }
}

struct HerdrUpdatesSheet: View {
    let model: AppModel
    @Bindable var herdr: HerdrModel
    let updates: [HerdrUpdateView]
    @Environment(\.dismiss) private var dismiss

    @State private var selected: Set<String> = []
    @State private var error: String?
    @State private var busy = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Available Herdr Updates")
                .font(.system(size: 15, weight: .semibold))

            List {
                ForEach(updates, id: \.id) { update in
                    Toggle(isOn: Binding(
                        get: { selected.contains(update.id) },
                        set: { on in
                            if on { selected.insert(update.id) } else { selected.remove(update.id) }
                        }
                    )) {
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(verbatim: "\(update.name) (\(update.kind == .mod ? "mod" : "layout"))")
                                    .font(.system(size: 13, weight: .medium))
                                Text(verbatim: update.commit.map { "\(update.source) · \($0)" } ?? update.source)
                                    .font(.system(size: 11))
                                    .foregroundStyle(.secondary)
                            }
                            Spacer()
                            if update.warningCount > 0 {
                                Image(systemName: "shield.fill")
                                    .foregroundStyle(StatusPalette.attention)
                            }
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
            selected = Set(updates.map(\.id))
        }
    }

    private func apply() {
        busy = true
        error = nil
        let modNames = updates.filter { $0.kind == .mod && selected.contains($0.id) }.map(\.name)
        let layoutNames = updates.filter { $0.kind == .layout && selected.contains($0.id) }.map(\.name)
        Task {
            defer { busy = false }
            do {
                let msg = try await model.engine.applyHerdrUpdates(
                    modNames: modNames,
                    layoutNames: layoutNames
                )
                await herdr.reload(using: model)
                await model.refreshOverview()
                model.showToast(msg)
                dismiss()
            } catch {
                self.error = error.localizedDescription
            }
        }
    }
}
