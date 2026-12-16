// Main window layout (`RootView`): one `NavigationSplitView` with `.sidebar` vibrancy, one top-level `.toolbar`
// observing model slices directly, and edge-to-edge workspace panes separated by 1px system hairlines.

import AppKit
import SwiftUI

struct RootView: View {
    @Bindable var model: AppModel

    var body: some View {
        Group {
            if Driver.isDriving {
                HSplitView {
                    if model.columnVisibility != .detailOnly {
                        SidebarColumn(model: model)
                            .frame(width: 204)
                            .frame(maxHeight: .infinity)
                            .background(Color(nsColor: .windowBackgroundColor))
                    }
                    WorkspaceColumn(model: model)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            } else {
                NavigationSplitView(columnVisibility: $model.columnVisibility) {
                    SidebarColumn(model: model)
                        .navigationSplitViewColumnWidth(min: 176, ideal: 204, max: 260)
                } detail: {
                    WorkspaceColumn(model: model)
                }
            }
        }
        .navigationTitle(model.place.title)
        .toolbar {
            ToolbarItem(placement: .navigation) {
                CompactPlacePicker(model: model)
            }
            ToolbarItem(placement: .status) {
                GatewayToolbarStatus(model: model)
            }
            ToolbarItemGroup(placement: .primaryAction) {
                PrimaryToolbarActions(model: model)
            }
        }
        .modifier(WorkspaceSearchModifier(model: model))
        .overlay(alignment: .bottom) {
            ToastBanner(model: model)
        }
        .dynamicTypeSize(scaledDynamicTypeSize(for: model.settings?.textScale ?? 1.0))
        .overlay(alignment: .bottomTrailing) {
            TourOverlay(model: model)
        }
        .alert("Patchbay Quit Unexpectedly Last Time", isPresented: Binding(
            get: { model.crashReportPath != nil },
            set: { shown in if !shown { model.crashReportPath = nil } }
        )) {
            Button("Show Crash Log in Finder") {
                if let path = model.crashReportPath, !Driver.isDriving {
                    NSWorkspace.shared.activateFileViewerSelecting([URL(filePath: path)])
                }
                model.crashReportPath = nil
            }
            Button("OK", role: .cancel) {
                model.crashReportPath = nil
            }
        } message: {
            Text("A crash report was saved to ~/Library/Logs/tech.phin.patchbay/.")
        }
        .task {
            AppLinks.wire(model)
            await model.initialLoad()
        }
        .onChange(of: model.place) { _, _ in
            CommandMenus.refresh()
            Task {
                await model.servers.reload(using: model)
                await model.clients.reload(using: model)
                await model.library.reload(using: model)
                await model.herdr.reload(using: model)
                await model.rack.reload(using: model)
            }
        }
        .onChange(of: model.filterText) { _, _ in
            Task {
                switch model.place {
                case .servers: await model.servers.reload(using: model)
                case .clients: await model.clients.reload(using: model)
                case .skills, .agents, .instructions: await model.library.reload(using: model)
                case .herdr: await model.herdr.reload(using: model)
                case .patchBay: break
                }
            }
        }
    }
}

/// Applies `.searchable` only on list-based Places so `Patch Bay` keeps an uncluttered hardware toolbar.
private struct WorkspaceSearchModifier: ViewModifier {
    @Bindable var model: AppModel
    private let suggestions = serverFilterSuggestions()

    func body(content: Content) -> some View {
        if model.place == .patchBay {
            content
        } else {
            content
                .searchable(
                    text: $model.filterText,
                    isPresented: $model.filterFocused,
                    placement: .toolbar,
                    prompt: model.place.filterPrompt
                )
                .searchSuggestions {
                    if model.place == .servers {
                        ForEach(suggestions, id: \.token) { suggestion in
                            HStack {
                                Text(suggestion.token)
                                    .font(.system(size: 12, design: .monospaced))
                                Text("— \(suggestion.description)")
                                    .font(.system(size: 12))
                                    .foregroundStyle(.secondary)
                            }
                            .searchCompletion(suggestion.token)
                        }
                    }
                }
        }
    }
}

/// Shown in compact width when the sidebar is collapsed (`docs/visual-design.md` §5.1).
private struct CompactPlacePicker: View {
    @Bindable var model: AppModel

    var body: some View {
        if model.columnVisibility == .detailOnly {
            let showRack = model.settings?.patchBay ?? true
            Picker("Place", selection: $model.place) {
                ForEach(Place.allCases.filter { $0 != .patchBay || showRack }) { place in
                    Label(place.title, systemImage: place.symbol)
                        .tag(place)
                }
            }
            .labelsHidden()
            .frame(width: 136)
        }
    }
}

/// Leading/status toolbar indicator: `● 127.0.0.1:7357` with a one-click Copy URL action (`docs/visual-design.md` §5.1).
struct GatewayToolbarStatus: View {
    let model: AppModel
    @State private var copied = false

    var body: some View {
        if let overview = model.overview {
            Button {
                guard !overview.url.isEmpty else { return }
                copyToPasteboard(overview.url)
                copied = true
                Task {
                    try? await Task.sleep(for: .seconds(1.2))
                    copied = false
                }
            } label: {
                HStack(spacing: 6) {
                    if overview.listening {
                        Circle()
                            .fill(StatusPalette.running)
                            .frame(width: 7, height: 7)
                            .accessibilityHidden(true)
                    } else {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .font(.system(size: 10))
                            .foregroundStyle(StatusPalette.danger)
                    }
                    Text(verbatim: overview.listening ? overview.endpoint : "Gateway stopped")
                        .font(.system(size: 12, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(.primary)
                    Image(systemName: copied ? "checkmark" : "doc.on.doc")
                        .font(.system(size: 10.5, weight: .medium))
                        .foregroundStyle(copied ? StatusPalette.running : .secondary)
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 4)
            }
            .buttonStyle(.plain)
            .help(overview.listening ? "Copy Gateway URL (\(overview.url))" : (overview.error ?? "Gateway is not listening"))
            .accessibilityLabel(overview.listening ? "Copy Gateway URL \(overview.endpoint)" : "Gateway stopped")
        }
    }
}

/// Contextual toolbar buttons observing model state directly so selection changes never rebuild `RootView`'s toolbar.
struct PrimaryToolbarActions: View {
    let model: AppModel

    var body: some View {
        CommandButton(id: "servers.reload", model: model, title: "Reload", symbol: "arrow.clockwise")
        switch model.place {
        case .patchBay, .servers:
            CommandButton(id: "servers.add", model: model, title: "Add Server", symbol: "plus")
            CommandButton(id: "servers.edit", model: model, title: "Edit Manifest", symbol: "doc.text")
        case .clients:
            CommandButton(id: "servers.import", model: model, title: "Import Servers", symbol: "square.and.arrow.down")
        case .skills:
            if AppCommands.command("skills.add") != nil {
                CommandButton(id: "skills.add", model: model, title: "Add Skills", symbol: "plus")
            } else {
                CommandButton(id: "servers.add", model: model, title: "Add Server", symbol: "plus")
            }
        case .agents:
            if AppCommands.command("agents.add") != nil {
                CommandButton(id: "agents.add", model: model, title: "Add Agents", symbol: "plus")
            }
        case .instructions:
            if AppCommands.command("instructions.add") != nil {
                CommandButton(id: "instructions.add", model: model, title: "Add Instructions", symbol: "plus")
            }
        case .herdr:
            CommandButton(id: "herdr.add", model: model, title: "Add Herdr Mods or Layouts", symbol: "plus")
        }
    }
}

/// Translucent `.sidebar` source list grouped into **Gateway** and **Library** with actionable-only badges.
struct SidebarColumn: View {
    @Bindable var model: AppModel

    var body: some View {
        Group {
            if Driver.isDriving {
                sidebarList
                    .listStyle(.inset)
                    .scrollContentBackground(.hidden)
                    .background(Color(nsColor: .windowBackgroundColor))
            } else {
                sidebarList
                    .listStyle(.sidebar)
            }
        }
    }

    private var sidebarList: some View {
        let showRack = model.settings?.patchBay ?? true
        return List(selection: $model.place) {
            Section("Gateway") {
                ForEach([Place.patchBay, .servers, .clients].filter { $0 != .patchBay || showRack }) { place in
                    SidebarRow(place: place, badge: model.attentionBadge(for: place))
                }
            }
            Section("Library") {
                ForEach([Place.skills, .agents, .instructions, .herdr]) { place in
                    SidebarRow(place: place, badge: model.attentionBadge(for: place))
                }
            }
        }
    }
}

private struct SidebarRow: View {
    let place: Place
    let badge: Int

    var body: some View {
        if badge > 0 {
            Label(place.title, systemImage: place.symbol)
                .badge(badge)
                .tag(place)
        } else {
            Label(place.title, systemImage: place.symbol)
                .tag(place)
        }
    }
}

/// Edge-to-edge workspace column: full-bleed for `Patch Bay`, or native `HSplitView` master-detail for list places.
struct WorkspaceColumn: View {
    let model: AppModel

    var body: some View {
        let scale = CGFloat(model.settings?.textScale ?? 1.0)
        ScaledWorkspaceContainer(scale: scale) {
            Group {
                switch model.place {
                case .patchBay:
                    PatchBayContainerView(model: model)
                case .servers:
                    ServersContainerView(model: model)
                case .clients:
                    ClientsContainerView(model: model)
                case .skills:
                    LibraryContainerView(model: model, kind: .skills)
                case .agents:
                    LibraryContainerView(model: model, kind: .agents)
                case .instructions:
                    LibraryContainerView(model: model, kind: .instructions)
                case .herdr:
                    HerdrContainerView(model: model)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Color(nsColor: .controlBackgroundColor))
        }
    }
}

/// Scales the workspace uniformly when `Settings.textScale` differs from `1.0` (`⌘=`, `⌘-`, `⌘0`).
private struct ScaledWorkspaceContainer<Content: View>: View {
    let scale: CGFloat
    @ViewBuilder let content: Content

    var body: some View {
        if abs(scale - 1.0) < 0.01 {
            content
        } else {
            GeometryReader { geo in
                let clamped = min(max(scale, 0.85), 2.0)
                content
                    .frame(
                        width: max(geo.size.width / clamped, 1),
                        height: max(geo.size.height / clamped, 1)
                    )
                    .scaleEffect(clamped, anchor: .topLeading)
                    .frame(width: geo.size.width, height: geo.size.height, alignment: .topLeading)
            }
        }
    }
}

/// Edge-to-edge two-pane split container with a 1px system hairline divider and zero floating card margins.
struct MasterDetailSplit<Master: View, Detail: View>: View {
    @ViewBuilder let master: Master
    @ViewBuilder let detail: Detail

    var body: some View {
        HSplitView {
            master
                .frame(minWidth: 248, idealWidth: 280, maxWidth: 380, maxHeight: .infinity)
                .background(Color(nsColor: .controlBackgroundColor))
            detail
                .frame(minWidth: 420, maxWidth: .infinity, maxHeight: .infinity)
                .background(Color(nsColor: .controlBackgroundColor))
        }
    }
}

enum LibraryPlaceKind: String {
    case skills
    case agents
    case instructions
}

private func scaledDynamicTypeSize(for scale: Float) -> DynamicTypeSize {
    switch scale {
    case ..<0.90: .small
    case 0.90..<1.05: .medium
    case 1.05..<1.20: .large
    case 1.20..<1.40: .xLarge
    default: .xxLarge
    }
}

private struct ToastBanner: View {
    let model: AppModel

    var body: some View {
        if let toast = model.activeToast {
            HStack(spacing: 10) {
                Text(toast.message)
                    .font(.system(size: 12, weight: .medium))
                if let undoTitle = toast.undoTitle {
                    Button(undoTitle) {
                        model.triggerToastUndo()
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.mini)
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 7)
            .background(.regularMaterial, in: .capsule)
            .overlay(Capsule().stroke(.separator, lineWidth: 0.5))
            .shadow(color: .black.opacity(0.12), radius: 8, y: 3)
            .padding(.bottom, 14)
            .transition(.move(edge: .bottom).combined(with: .opacity))
        }
    }
}
