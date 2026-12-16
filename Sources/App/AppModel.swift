// Application state (`AppModel`) and background FFI dispatcher (`Engine`).
// Every call to `Core` runs off the main actor via `@concurrent`, and driven runs never touch the user's real configs
// or Keychain.

import AppKit
import Observation
import SwiftUI

enum PlaceGroup: String {
    case gateway = "Gateway"
    case library = "Library"
}

enum Place: String, CaseIterable, Hashable, Identifiable {
    case patchBay = "patch-bay"
    case servers = "servers"
    case clients = "clients"
    case skills = "skills"
    case agents = "agents"
    case instructions = "instructions"
    case herdr = "herdr"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .patchBay: "Patch Bay"
        case .servers: "Servers"
        case .clients: "Clients"
        case .skills: "Skills"
        case .agents: "Agents"
        case .instructions: "Instructions"
        case .herdr: "Herdr"
        }
    }

    var symbol: String {
        switch self {
        case .patchBay: "cable.connector.horizontal"
        case .servers: "server.rack"
        case .clients: "macwindow.on.rectangle"
        case .skills: "book.closed"
        case .agents: "person.crop.rectangle"
        case .instructions: "list.bullet.rectangle.portrait"
        case .herdr: "square.grid.2x2"
        }
    }

    var group: PlaceGroup {
        switch self {
        case .patchBay, .servers, .clients: .gateway
        case .skills, .agents, .instructions, .herdr: .library
        }
    }

    var filterPrompt: String {
        switch self {
        case .patchBay: "Filter"
        case .servers: "Filter (is:waiting, team:…)"
        case .clients: "Filter clients"
        case .skills: "Filter skills"
        case .agents: "Filter agents"
        case .instructions: "Filter instructions"
        case .herdr: "Filter mods and layouts"
        }
    }
}

struct ToastState: Equatable {
    let id = UUID()
    let message: String
    let undoTitle: String?
}

@MainActor @Observable
final class AppModel {
    var place: Place = .patchBay
    var columnVisibility: NavigationSplitViewVisibility = .all
    var overview: GatewayOverview?
    var settings: SettingsView?
    var filterText = ""
    var filterFocused = false
    var showingKeysSheet = false
    var activeToast: ToastState?
    var crashReportPath: String?
    var error: String?
    var loaded = false
    var tourStepIndex: Int?

    let palette = PaletteModel()
    let servers = ServersModel()
    let clients = ClientsModel()
    let library = LibraryModel()
    let herdr = HerdrModel()
    let rack = PatchBayModel()
    let engine: Engine
    let undoManager = UndoManager()

    @ObservationIgnored private var toastUndoAction: (@MainActor () async -> Void)?
    @ObservationIgnored private var initialLoadStarted = false
    @ObservationIgnored private var watchersStarted = false

    /// Hooks set by feature slices so top-level commands and navigation stay decoupled.
    @ObservationIgnored var onReloadSlices: (() async -> Void)?
    @ObservationIgnored var onSelectAdjacent: ((Int) -> Void)?
    @ObservationIgnored var hasAdjacentItems: (() -> Bool)?
    @ObservationIgnored var onOpenAddServer: (() -> Void)?
    @ObservationIgnored var onOpenSubscribeTeam: (() -> Void)?
    @ObservationIgnored var onOpenSubscribeLiteLlm: (() -> Void)?
    @ObservationIgnored var onOpenImportServers: (() async -> Void)?
    @ObservationIgnored var onOpenExportServers: (() -> Void)?
    @ObservationIgnored var onCheckTeams: (() async -> Void)?
    @ObservationIgnored var onCloseActiveSheets: (() -> Void)?

    init() {
        do {
            engine = try Engine.open()
        } catch {
            engine = Engine(core: Core.inMemory())
            self.error = "\(error)"
        }
    }

    func initialLoad() async {
        guard !initialLoadStarted else { return }
        initialLoadStarted = true
        AppLinks.wire(self)
        let loadedSettings = await engine.loadSettings()
        settings = loadedSettings
        UpdateChecker.shared.setBetaChannel(loadedSettings.betaUpdates)
        applyAppearance(loadedSettings.appearance)
        if !loadedSettings.patchBay && place == .patchBay {
            place = .servers
        }
        overview = await engine.overview()
        await servers.reload(using: self)
        await clients.reload(using: self)
        await library.reload(using: self)
        await herdr.reload(using: self)
        await rack.reload(using: self)
        if !Driver.isDriving {
            syncGlobalHotkey(loadedSettings.hotkey)
            let diagnostics = FileManager.default.homeDirectoryForCurrentUser
                .appending(path: "Library/Logs/DiagnosticReports")
                .path(percentEncoded: false)
            crashReportPath = unseenCrashReport(
                logs: AppLog.folder.path(percentEncoded: false),
                diagnostics: diagnostics,
                process: ProcessInfo.processInfo.processName
            )
            let alreadyWelcomed = await engine.wasWelcomed()
            if !PatchbayEntry.launchedInBackground
                && overview?.connectedClients == 0
                && !alreadyWelcomed
            {
                await engine.markWelcomed()
                CommandActions.openWelcomeWindow?()
            }
            syncDockPolicy()
        }
        await onReloadSlices?()
        loaded = true
        CommandMenus.refresh()
        startWatchersIfNeeded()
    }

    @discardableResult
    func syncGlobalHotkey(_ hotkeyText: String) -> OSStatus {
        guard !Driver.isDriving else { return noErr }
        guard !hotkeyText.isEmpty, let parsed = readHotkey(text: hotkeyText) else {
            GlobalHotkey.shared.unregister()
            return OSStatus(paramErr)
        }
        GlobalHotkey.shared.onPress = {
            NSApp.setActivationPolicy(.regular)
            CommandActions.openMainWindow?()
            NSApp.activate()
        }
        return GlobalHotkey.shared.register(parsed)
    }

    private func startWatchersIfNeeded() {
        guard !watchersStarted else { return }
        watchersStarted = true

        Task { @MainActor [weak self] in
            while let self, !Task.isCancelled {
                let currentTick = self.overview?.changeTick ?? 0
                let nextTick = await self.engine.waitForChange(sinceTick: currentTick, timeoutMs: 1500)
                if nextTick != currentTick {
                    await self.refreshAllFromTick()
                }
            }
        }

        if !Driver.isDriving {
            Task { @MainActor [weak self] in
                while let self, !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(3600))
                    guard !Task.isCancelled, self.settings?.checkTeams == true else { continue }
                    let found = (try? await self.engine.checkTeams()) ?? []
                    if !found.isEmpty {
                        await self.refreshAllFromTick()
                    }
                }
            }
        }
    }

    func reloadActivePlace() async {
        switch place {
        case .patchBay: await rack.reload(using: self)
        case .servers: await servers.reload(using: self)
        case .clients: await clients.reload(using: self)
        case .skills, .agents, .instructions: await library.reload(using: self)
        case .herdr: await herdr.reload(using: self)
        }
    }

    private func refreshAllFromTick() async {
        overview = await engine.overview()
        await refreshPendingApprovals()
        await reloadActivePlace()
        CommandMenus.refresh()
    }

    func refreshPendingApprovals() async {
        let approvals = await engine.listPendingApprovals()
        ToolApprovalWindowController.shared.sync(approvals: approvals, app: self)
    }

    func respondToApproval(id: UInt64, decision: ApprovalDecisionView) async {
        _ = await engine.respondToApproval(id: id, decision: decision)
        await refreshPendingApprovals()
    }

    func syncDockPolicy() {
        guard !Driver.isDriving else { return }
        let hideDock = settings?.hideDock ?? false
        let hasVisibleWindow = NSApp.windows.contains { win in
            win.isVisible
                && win.level == .normal
                && !String(describing: Swift.type(of: win)).contains("StatusBar")
        }
        let target: NSApplication.ActivationPolicy = (hideDock && !hasVisibleWindow) ? .accessory : .regular
        if NSApp.activationPolicy() != target {
            NSApp.setActivationPolicy(target)
        }
    }

    func reloadAll() async {
        overview = await engine.reloadGateway()
        settings = await engine.loadSettings()
        await servers.reload(using: self)
        await clients.reload(using: self)
        await library.reload(using: self)
        await herdr.reload(using: self)
        await rack.reload(using: self)
        await onReloadSlices?()
        CommandMenus.refresh()
    }

    func refreshOverview() async {
        overview = await engine.overview()
        CommandMenus.refresh()
    }

    func attentionBadge(for place: Place) -> Int {
        guard let overview else { return 0 }
        return switch place {
        case .patchBay, .clients: 0
        case .servers: Int(overview.serversAttention)
        case .skills: Int(overview.skillsAttention)
        case .agents: Int(overview.agentsAttention)
        case .instructions: Int(overview.instructionsAttention)
        case .herdr: Int(overview.herdrAttention)
        }
    }

    var totalAttentionCount: Int {
        guard let overview else { return 0 }
        return Int(
            overview.serversAttention
                + overview.skillsAttention
                + overview.agentsAttention
                + overview.instructionsAttention
                + overview.herdrAttention
        )
    }

    var canSelectAdjacent: Bool {
        switch place {
        case .servers: !servers.rows.isEmpty
        case .clients: !clients.clients.isEmpty
        case .skills: !library.skills.isEmpty
        case .agents: !library.agents.isEmpty
        case .instructions: !library.instructions.isEmpty
        case .herdr: !herdr.items.isEmpty
        default: hasAdjacentItems?() ?? false
        }
    }

    func selectAdjacent(_ delta: Int) {
        switch place {
        case .servers: servers.selectAdjacent(delta)
        case .clients: clients.selectAdjacent(delta)
        case .skills: library.selectAdjacent(delta, for: .skill)
        case .agents: library.selectAdjacent(delta, for: .agent)
        case .instructions: library.selectAdjacent(delta, for: .instruction)
        case .herdr: herdr.selectAdjacent(delta)
        default: onSelectAdjacent?(delta)
        }
    }

    func openAddServerSheet() {
        place = .servers
        servers.activeSheet = .addServer()
    }

    func openSubscribeTeamSheet() {
        place = .servers
        servers.activeSheet = .subscribeTeam
    }

    func openSubscribeLiteLlmSheet() {
        place = .servers
        servers.activeSheet = .subscribeLiteLlm
    }

    func openImportServersSheet() async {
        await servers.openImportSheet(app: self)
    }

    func openExportServersSheet() {
        place = .servers
        servers.activeSheet = .exportServers
    }

    func checkTeamUpdates() async {
        await servers.checkTeams(app: self)
    }

    func closeAllSheets() {
        showingKeysSheet = false
        palette.close()
        servers.activeSheet = nil
        library.activeSheet = nil
        herdr.activeSheet = nil
        onCloseActiveSheets?()
    }

    func editManifestInDefaultApp() {
        guard let path = overview?.manifestPath, !path.isEmpty else { return }
        if Driver.isDriving {
            AppLog.shared.info("would open manifest \(path)")
            return
        }
        NSWorkspace.shared.open(URL(filePath: path))
    }

    func installCommandLineTool() async {
        guard let exe = Bundle.main.executableURL?.path(percentEncoded: false) else { return }
        let home = await engine.clientHomePath()
        do {
            let msg = try await engine.installCli(binary: exe, home: home)
            showToast(msg)
        } catch {
            self.error = "\(error)"
        }
    }

    func toggleRackSection(servers: Bool) async {
        guard var current = settings else { return }
        if servers {
            current.patchBayServers.toggle()
        } else {
            current.patchBaySkills.toggle()
        }
        do {
            settings = try await engine.saveSettings(current)
            CommandMenus.refresh()
        } catch {
            self.error = "\(error)"
        }
    }

    func stepTextScale(_ steps: Int32) async {
        do {
            _ = try await engine.stepTextSize(steps)
            settings = await engine.loadSettings()
            CommandMenus.refresh()
        } catch {
            self.error = "\(error)"
        }
    }

    func updateSettings(_ mutate: (inout SettingsView) -> Void) async {
        guard var current = settings else { return }
        mutate(&current)
        do {
            let saved = try await engine.saveSettings(current)
            settings = saved
            UpdateChecker.shared.setBetaChannel(saved.betaUpdates)
            applyAppearance(saved.appearance)
            if !saved.patchBay && place == .patchBay {
                place = .servers
            }
            syncDockPolicy()
            CommandMenus.refresh()
        } catch {
            self.error = "\(error)"
        }
    }

    func applyAppearance(_ mode: AppearanceMode) {
        // Driven runs set their forced appearance in `AppDelegate`.
        guard !Driver.isDriving else { return }
        switch mode {
        case .system:
            NSApp.appearance = nil
        case .light:
            NSApp.appearance = NSAppearance(named: .aqua)
        case .dark:
            NSApp.appearance = NSAppearance(named: .darkAqua)
        }
    }

    func showToast(
        _ message: String,
        undoTitle: String? = nil,
        undo: (@MainActor () async -> Void)? = nil
    ) {
        let toast = ToastState(message: message, undoTitle: undoTitle)
        activeToast = toast
        toastUndoAction = undo
        Task {
            try? await Task.sleep(for: .seconds(undo != nil ? 4.5 : 2.4))
            if activeToast?.id == toast.id {
                activeToast = nil
                toastUndoAction = nil
            }
        }
    }

    func triggerToastUndo() {
        guard let action = toastUndoAction else { return }
        activeToast = nil
        toastUndoAction = nil
        Task { @MainActor in
            await action()
        }
    }

    func registerUndo(
        _ name: String,
        undo: @escaping @MainActor () async -> Void,
        redo: @escaping @MainActor () async -> Void
    ) {
        undoManager.setActionName(name)
        undoManager.registerUndo(withTarget: self) { target in
            Task { @MainActor in
                await undo()
                target.registerUndo(name, undo: redo, redo: undo)
            }
        }
        CommandMenus.refresh()
    }

    func startTour() {
        tourStepIndex = 0
    }
}

struct Engine: Sendable {
    let core: Core

    static func open() throws -> Engine {
        let env = ProcessInfo.processInfo.environment
        if Driver.isDriving || env["PATCHBAY_DRIVEN"] == "1" {
            guard let folder = env["PATCHBAY_HOME"], !folder.isEmpty else {
                return Engine(core: Core.inMemory())
            }
            let seedTeam = env["PATCHBAY_SHOT_TEAM"] == "1"
            return Engine(core: try Core.openDriven(folder: folder, seedTeam: seedTeam))
        }
        return Engine(core: try Core.openLive(patchbayHome: env["PATCHBAY_HOME"]))
    }

    @concurrent func overview() async -> GatewayOverview {
        core.overview()
    }

    @concurrent func reloadGateway() async -> GatewayOverview {
        core.reloadGateway()
    }

    @concurrent func loadSettings() async -> SettingsView {
        core.loadSettings()
    }

    @concurrent func saveSettings(_ view: SettingsView) async throws -> SettingsView {
        try core.saveSettings(updated: view)
    }

    @concurrent func stepTextSize(_ steps: Int32) async throws -> Float {
        try core.stepTextSize(steps: steps)
    }

    @concurrent func clientHomePath() async -> String {
        core.clientHomePath()
    }

    @concurrent func installCli(binary: String, home: String) async throws -> String {
        try installCliLink(binary: binary, home: home)
    }

    @concurrent func cliState(binary: String, home: String) async -> CliInstallState {
        cliInstallState(binary: binary, home: home)
    }

    @concurrent func waitForChange(sinceTick: UInt64, timeoutMs: UInt32) async -> UInt64 {
        core.waitForChange(sinceTick: sinceTick, timeoutMs: timeoutMs)
    }

    @concurrent func wasWelcomed() async -> Bool {
        core.wasWelcomed()
    }

    @concurrent func markWelcomed() async {
        core.markWelcomed()
    }

    @concurrent func manifestText() async -> String {
        core.manifestText()
    }

    @concurrent func restoreManifestText(_ text: String) async throws {
        try core.restoreManifestText(text: text)
    }

    @concurrent func listPendingApprovals() async -> [PendingApprovalView] {
        core.listPendingApprovals()
    }

    @concurrent func respondToApproval(id: UInt64, decision: ApprovalDecisionView) async -> Bool {
        core.respondToApproval(id: id, decision: decision)
    }
}
