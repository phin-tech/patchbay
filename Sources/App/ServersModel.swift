// State, UniFFI calls, and contextual Commands for the `Servers` place, Service Catalog, Client Import/Export,
// and Pending Team Manifest Reviews.

import AppKit
import Observation
import SwiftUI

enum ServersActiveSheet: Identifiable {
    case addServer(initialTab: AddServerTab = .catalog)
    case editServer(ServerEditFormView)
    case subscribeTeam
    case subscribeLiteLlm
    case importServers(GatheredClientImportsView)
    case exportServers
    case toolDetail(serverName: String, detail: ToolDetailView)

    var id: String {
        switch self {
        case .addServer: "addServer"
        case .editServer(let form): "editServer-\(form.name)"
        case .subscribeTeam: "subscribeTeam"
        case .subscribeLiteLlm: "subscribeLiteLlm"
        case .importServers: "importServers"
        case .exportServers: "exportServers"
        case .toolDetail(let serverName, let detail): "toolDetail-\(serverName)-\(detail.name)"
        }
    }
}

enum AddServerTab: String, CaseIterable, Identifiable {
    case catalog = "Catalog"
    case paste = "Paste Config or URL"
    var id: String { rawValue }
}

@MainActor @Observable
final class ServersModel {
    var rows: [ServerRowView] = []
    var selectedName: String?
    var pendingTeams: [PendingTeamView] = []
    var teams: [TeamSubscriptionRow] = []
    var reviewingTeamFolder: String?
    var replacingSecretForServer: String?
    var activeSheet: ServersActiveSheet?
    var bannerError: String?
    var isWorking = false

    var selectedServer: ServerRowView? {
        guard let selectedName else { return rows.first }
        return rows.first { $0.name == selectedName } ?? rows.first
    }

    var reviewingTeam: PendingTeamView? {
        guard let reviewingTeamFolder else { return nil }
        return pendingTeams.first { $0.folder == reviewingTeamFolder }
    }

    func reload(using app: AppModel) async {
        let engine = app.engine
        let filter = app.place == .servers ? app.filterText : ""
        async let fetchedRows = engine.listServers(filter: filter)
        async let fetchedPending = engine.pendingTeamUpdates()
        async let fetchedTeams = engine.listTeams()
        let (nextRows, nextPending, nextTeams) = await (fetchedRows, fetchedPending, fetchedTeams)
        rows = nextRows
        pendingTeams = nextPending
        teams = nextTeams

        if let folder = reviewingTeamFolder, !nextPending.contains(where: { $0.folder == folder }) {
            reviewingTeamFolder = nil
        }
        if let current = selectedName, !nextRows.contains(where: { $0.name == current }) {
            selectedName = nextRows.first?.name
        } else if selectedName == nil {
            selectedName = nextRows.first?.name
        }
        CommandMenus.refresh()
    }

    func selectServer(_ name: String) {
        reviewingTeamFolder = nil
        selectedName = name
        CommandMenus.refresh()
    }

    func selectAdjacent(_ delta: Int) {
        guard !rows.isEmpty else { return }
        reviewingTeamFolder = nil
        let currentIndex = selectedName.flatMap { name in rows.firstIndex { $0.name == name } } ?? 0
        let nextIndex = (currentIndex + delta + rows.count) % rows.count
        selectedName = rows[nextIndex].name
        CommandMenus.refresh()
    }

    func openPendingReview(_ folder: String? = nil) {
        if let folder {
            reviewingTeamFolder = folder
        } else {
            reviewingTeamFolder = pendingTeams.first?.folder
        }
        CommandMenus.refresh()
    }

    func setEnabled(_ name: String, enabled: Bool, app: AppModel, registerUndo: Bool = true) async {
        do {
            try await app.engine.setServerEnabled(name: name, enabled: enabled)
            await reload(using: app)
            await app.refreshOverview()
            if registerUndo {
                let redoAction: @MainActor () async -> Void = {
                    await self.setEnabled(name, enabled: enabled, app: app, registerUndo: false)
                }
                let undoAction: @MainActor () async -> Void = {
                    await self.setEnabled(name, enabled: !enabled, app: app, registerUndo: false)
                }
                app.registerUndo(enabled ? "Turn On \(name)" : "Turn Off \(name)", undo: undoAction, redo: redoAction)
                app.showToast(enabled ? "Turned \(name) on" : "Turned \(name) off", undoTitle: "Undo", undo: undoAction)
            }
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func saveSecret(account: String, secret: String, serverName: String, app: AppModel) async {
        isWorking = true
        defer { isWorking = false }
        do {
            try await app.engine.saveSecret(account: account, secret: secret)
            if replacingSecretForServer == serverName {
                replacingSecretForServer = nil
            }
            await reload(using: app)
            await app.refreshOverview()
            app.showToast("Saved key to Keychain")
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func restart(_ name: String, app: AppModel) async {
        isWorking = true
        defer { isWorking = false }
        await app.engine.restartServer(name: name)
        await reload(using: app)
        await app.refreshOverview()
    }

    func signIn(_ name: String, app: AppModel) async {
        isWorking = true
        defer { isWorking = false }
        do {
            try await app.engine.signInServer(name: name)
            await reload(using: app)
            await app.refreshOverview()
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func signOut(_ name: String, app: AppModel) async {
        await app.engine.signOutServer(name: name)
        await reload(using: app)
        await app.refreshOverview()
    }

    func removeServer(_ name: String, app: AppModel) async {
        let beforeManifest = await app.engine.manifestText()
        do {
            let msg = try await app.engine.removeServer(name: name)
            await reload(using: app)
            await app.refreshOverview()
            let undoAction: @MainActor () async -> Void = {
                try? await app.engine.restoreManifestText(beforeManifest)
                await self.reload(using: app)
                await app.refreshOverview()
            }
            let redoAction: @MainActor () async -> Void = {
                _ = try? await app.engine.removeServer(name: name)
                await self.reload(using: app)
                await app.refreshOverview()
            }
            app.registerUndo("Remove \(name)", undo: undoAction, redo: redoAction)
            app.showToast(msg, undoTitle: "Undo", undo: undoAction)
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func setToolExposed(serverName: String, toolName: String, exposed: Bool, app: AppModel) async {
        do {
            try await app.engine.setToolExposed(serverName: serverName, toolName: toolName, exposed: exposed)
            await reload(using: app)
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func setToolPolicy(serverName: String, toolName: String, policy: ToolPolicyView, app: AppModel) async {
        do {
            try await app.engine.setToolPolicy(serverName: serverName, toolName: toolName, policy: policy)
            await reload(using: app)
            if case .toolDetail(let openServer, let openDetail) = activeSheet,
                openServer == serverName, openDetail.name == toolName,
                let refreshed = await app.engine.toolDetail(serverName: serverName, toolName: toolName)
            {
                activeSheet = .toolDetail(serverName: serverName, detail: refreshed)
            }
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func openToolDetail(serverName: String, toolName: String, app: AppModel) async {
        if let detail = await app.engine.toolDetail(serverName: serverName, toolName: toolName) {
            activeSheet = .toolDetail(serverName: serverName, detail: detail)
        }
    }

    func allowAllTools(serverName: String, app: AppModel) async {
        do {
            try await app.engine.allowAllTools(serverName: serverName)
            await reload(using: app)
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func openEditSheet(for name: String, app: AppModel) async {
        do {
            let form = try await app.engine.serverEditForm(name: name)
            activeSheet = .editServer(form)
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func openImportSheet(app: AppModel) async {
        let gathered = await app.engine.gatherClientImports()
        app.place = .servers
        activeSheet = .importServers(gathered)
    }

    func checkTeams(app: AppModel) async {
        isWorking = true
        defer { isWorking = false }
        do {
            let found = try await app.engine.checkTeams()
            await reload(using: app)
            await app.refreshOverview()
            if let first = found.first {
                reviewingTeamFolder = first.folder
                app.place = .servers
            } else {
                app.showToast("All teams are up to date")
            }
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func acceptPendingTeam(_ pending: PendingTeamView, app: AppModel) async {
        isWorking = true
        defer { isWorking = false }
        do {
            let message = try await app.engine.acceptPendingTeam(folder: pending.folder, commit: pending.commit)
            reviewingTeamFolder = nil
            await reload(using: app)
            await app.refreshOverview()
            app.showToast(message)
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func dismissPendingTeam(_ folder: String, app: AppModel) async {
        await app.engine.dismissPendingTeam(folder: folder)
        if reviewingTeamFolder == folder {
            reviewingTeamFolder = nil
        }
        await reload(using: app)
        await app.refreshOverview()
    }

    func removeTeam(_ folder: String, app: AppModel) async {
        do {
            try await app.engine.removeTeam(folder: folder)
            await reload(using: app)
            await app.refreshOverview()
            app.showToast("Removed team \(folder)")
        } catch {
            bannerError = error.localizedDescription
        }
    }
}

extension Engine {
    @concurrent func listServers(filter: String) async -> [ServerRowView] {
        core.listServers(filter: filter)
    }

    @concurrent func setServerEnabled(name: String, enabled: Bool) async throws {
        try core.setServerEnabled(name: name, enabled: enabled)
    }

    @concurrent func saveSecret(account: String, secret: String) async throws {
        try core.saveSecret(account: account, secret: secret)
    }

    @concurrent func restartServer(name: String) async {
        core.restartServer(name: name)
    }

    @concurrent func signInServer(name: String) async throws {
        try core.signInServer(name: name)
    }

    @concurrent func signOutServer(name: String) async {
        core.signOutServer(name: name)
    }

    @concurrent func removeServer(name: String) async throws -> String {
        try core.removeServer(name: name)
    }

    @concurrent func setToolExposed(serverName: String, toolName: String, exposed: Bool) async throws {
        try core.setToolExposed(serverName: serverName, toolName: toolName, exposed: exposed)
    }

    @concurrent func setToolPolicy(serverName: String, toolName: String, policy: ToolPolicyView) async throws {
        try core.setToolPolicy(serverName: serverName, toolName: toolName, policy: policy)
    }

    @concurrent func toolDetail(serverName: String, toolName: String) async -> ToolDetailView? {
        core.toolDetail(serverName: serverName, toolName: toolName)
    }

    @concurrent func allowAllTools(serverName: String) async throws {
        try core.allowAllTools(serverName: serverName)
    }

    @concurrent func previewPasteServers(text: String) async throws -> [PastedPreviewServer] {
        try core.previewPasteServers(text: text)
    }

    @concurrent func addPastedServers(text: String, overrideName: String?) async throws -> [String] {
        try core.addPastedServers(text: text, overrideSingleName: overrideName)
    }

    @concurrent func serverEditForm(name: String) async throws -> ServerEditFormView {
        try core.serverEditForm(name: name)
    }

    @concurrent func saveServerEditForm(originalName: String, form: ServerEditFormView) async throws -> String {
        try core.saveServerEditForm(originalName: originalName, form: form)
    }

    @concurrent func serverTomlBlock(name: String) async -> String? {
        core.serverTomlBlock(name: name)
    }

    @concurrent func catalogCategories() async -> [CatalogCategoryView] {
        core.catalogCategories()
    }

    @concurrent func listCatalog(query: String, categoryId: String?) async -> [CatalogServerView] {
        core.listCatalog(query: query, categoryIdFilter: categoryId)
    }

    @concurrent func addCatalogServer(
        serverId: String,
        params: [CatalogParamInput],
        installPairedSkills: Bool
    ) async throws -> String {
        try core.addCatalogServer(
            serverId: serverId,
            params: params,
            installPairedSkills: installPairedSkills
        )
    }

    @concurrent func importCatalogFile(path: String) async throws -> String {
        try core.importCatalogFile(path: path)
    }

    @concurrent func exportCatalogJson() async -> String {
        core.exportCatalogJson()
    }

    @concurrent func gatherClientImports() async -> GatheredClientImportsView {
        core.gatherClientImports()
    }

    @concurrent func applyClientImports(
        selections: [ClientImportSelection],
        removeFromClients: Bool
    ) async throws -> String {
        try core.applyClientImports(selections: selections, removeFromClients: removeFromClients)
    }

    @concurrent func exportServersToml(names: [String], teamName: String?) async throws -> String {
        try core.exportServersToml(names: names, teamName: teamName)
    }

    @concurrent func listTeams() async -> [TeamSubscriptionRow] {
        core.listTeams()
    }

    @concurrent func pendingTeamUpdates() async -> [PendingTeamView] {
        core.pendingTeamUpdates()
    }

    @concurrent func checkTeams() async throws -> [PendingTeamView] {
        try core.checkTeams()
    }

    @concurrent func previewTeamSubscription(
        url: String,
        branch: String?,
        customName: String?
    ) async throws -> PendingTeamView {
        try core.previewTeamSubscription(url: url, branch: branch, customName: customName)
    }

    @concurrent func previewLiteLlmSubscription(
        url: String,
        customName: String?,
        apiKey: String
    ) async throws -> PendingTeamView {
        try core.previewLitellmSubscription(url: url, customName: customName, apiKey: apiKey)
    }

    @concurrent func acceptPendingTeam(folder: String, commit: String) async throws -> String {
        try core.acceptPendingTeam(folder: folder, commit: commit)
    }

    @concurrent func dismissPendingTeam(folder: String) async {
        core.dismissPendingTeam(folder: folder)
    }

    @concurrent func removeTeam(folder: String) async throws {
        try core.removeTeam(folder: folder)
    }

    @concurrent func initTeamRepository(folderPath: String, teamName: String?) async throws -> String {
        try core.initTeamRepository(folderPath: folderPath, teamName: teamName)
    }
}

/// Contextual server & team commands registered into `AppCommands.servers` (`commands; shortcuts` checks parity).
@MainActor
enum ServersCommandSet {
    static var commands: [AppCommand] { [
        AppCommand(
            id: "servers.change",
            name: "Edit Server…",
            place: MenuPlace(spot: .servers, section: 1),
            keywords: ["edit", "command", "url", "headers", "env"],
            inRowMenu: true,
            symbol: "pencil",
            isEnabled: {
                guard $0.model.place == .servers, let server = $0.model.servers.selectedServer else { return false }
                return server.team == nil
            }
        ) { context in
            guard let server = context.model.servers.selectedServer else { return }
            Task { await context.model.servers.openEditSheet(for: server.name, app: context.model) }
        },
        AppCommand(
            id: "servers.turn-on",
            name: "Turn On",
            place: MenuPlace(spot: .servers, section: 1),
            keywords: ["enable", "start"],
            inRowMenu: true,
            symbol: "power",
            isEnabled: {
                guard $0.model.place == .servers, let server = $0.model.servers.selectedServer else { return false }
                return !server.enabled
            }
        ) { context in
            guard let server = context.model.servers.selectedServer else { return }
            Task { await context.model.servers.setEnabled(server.name, enabled: true, app: context.model) }
        },
        AppCommand(
            id: "servers.turn-off",
            name: "Turn Off",
            place: MenuPlace(spot: .servers, section: 1),
            keywords: ["disable", "stop"],
            inRowMenu: true,
            symbol: "power",
            isEnabled: {
                guard $0.model.place == .servers, let server = $0.model.servers.selectedServer else { return false }
                return server.enabled
            }
        ) { context in
            guard let server = context.model.servers.selectedServer else { return }
            Task { await context.model.servers.setEnabled(server.name, enabled: false, app: context.model) }
        },
        AppCommand(
            id: "servers.restart",
            name: "Restart Server",
            place: MenuPlace(spot: .servers, section: 1),
            keywords: ["restart", "reconnect"],
            inRowMenu: true,
            symbol: "arrow.clockwise",
            isEnabled: {
                guard $0.model.place == .servers, let server = $0.model.servers.selectedServer else { return false }
                return server.state == .running || server.state == .failed
            }
        ) { context in
            guard let server = context.model.servers.selectedServer else { return }
            Task { await context.model.servers.restart(server.name, app: context.model) }
        },
        AppCommand(
            id: "servers.sign-in",
            name: "Sign In…",
            place: MenuPlace(spot: .servers, section: 1),
            keywords: ["oauth", "authenticate", "browser"],
            inRowMenu: true,
            symbol: "person.badge.key",
            isEnabled: {
                guard $0.model.place == .servers, let server = $0.model.servers.selectedServer else { return false }
                return server.state == .needsSignIn
            }
        ) { context in
            guard let server = context.model.servers.selectedServer else { return }
            Task { await context.model.servers.signIn(server.name, app: context.model) }
        },
        AppCommand(
            id: "servers.sign-out",
            name: "Sign Out",
            place: MenuPlace(spot: .servers, section: 1),
            keywords: ["oauth", "revoke", "token"],
            inRowMenu: true,
            isEnabled: {
                guard $0.model.place == .servers, let server = $0.model.servers.selectedServer else { return false }
                return server.oauth && server.state == .running
            }
        ) { context in
            guard let server = context.model.servers.selectedServer else { return }
            Task { await context.model.servers.signOut(server.name, app: context.model) }
        },
        AppCommand(
            id: "servers.change-key",
            name: "Replace Secret…",
            place: MenuPlace(spot: .servers, section: 1),
            keywords: ["keychain", "token", "secret", "api key"],
            inRowMenu: true,
            symbol: "key",
            isEnabled: {
                guard $0.model.place == .servers, let server = $0.model.servers.selectedServer else { return false }
                return !server.allSecrets.isEmpty && server.state != .needsSecret
            }
        ) { context in
            guard let server = context.model.servers.selectedServer else { return }
            context.model.servers.replacingSecretForServer = server.name
        },
        AppCommand(
            id: "servers.remove",
            name: "Remove Server",
            place: MenuPlace(spot: .servers, section: 1),
            keywords: ["delete", "uninstall"],
            inRowMenu: true,
            symbol: "trash",
            isEnabled: {
                $0.model.place == .servers && $0.model.servers.selectedServer != nil
            }
        ) { context in
            guard let server = context.model.servers.selectedServer else { return }
            Task { await context.model.servers.removeServer(server.name, app: context.model) }
        },
        AppCommand(
            id: "teams.review",
            name: "Review Pending Team Update",
            place: MenuPlace(spot: .servers, section: 2),
            keywords: ["diff", "manifest", "accept", "team"],
            symbol: "doc.badge.gearshape",
            isEnabled: { !$0.model.servers.pendingTeams.isEmpty }
        ) { context in
            context.model.place = .servers
            context.model.servers.openPendingReview()
        },
        AppCommand(
            id: "teams.init",
            name: "New Team Repository…",
            place: MenuPlace(spot: .servers, section: 2),
            keywords: ["scaffold", "git", "share", "manifest"]
        ) { context in
            guard !Driver.isDriving else { return }
            let panel = NSOpenPanel()
            panel.canChooseDirectories = true
            panel.canChooseFiles = false
            panel.canCreateDirectories = true
            panel.prompt = "Create Team Repository"
            guard panel.runModal() == .OK, let url = panel.url else { return }
            Task { @MainActor in
                do {
                    let path = try await context.model.engine.initTeamRepository(
                        folderPath: url.path(percentEncoded: false),
                        teamName: nil
                    )
                    context.model.showToast("Created \(URL(filePath: path).lastPathComponent)")
                } catch {
                    context.model.servers.bannerError = error.localizedDescription
                }
            }
        },
        AppCommand(
            id: "servers.import-catalog",
            name: "Import Service Catalog…",
            place: MenuPlace(spot: .servers, section: 2),
            keywords: ["json", "catalog", "share"]
        ) { context in
            guard !Driver.isDriving else { return }
            let panel = NSOpenPanel()
            panel.allowedContentTypes = [.json]
            panel.canChooseFiles = true
            panel.canChooseDirectories = false
            guard panel.runModal() == .OK, let url = panel.url else { return }
            Task { @MainActor in
                do {
                    let msg = try await context.model.engine.importCatalogFile(
                        path: url.path(percentEncoded: false)
                    )
                    context.model.showToast(msg)
                } catch {
                    context.model.servers.bannerError = error.localizedDescription
                }
            }
        },
        AppCommand(
            id: "servers.export-catalog",
            name: "Export Service Catalog…",
            place: MenuPlace(spot: .servers, section: 2),
            keywords: ["json", "catalog", "share"]
        ) { context in
            guard !Driver.isDriving else { return }
            Task { @MainActor in
                let json = await context.model.engine.exportCatalogJson()
                let panel = NSSavePanel()
                panel.allowedContentTypes = [.json]
                panel.nameFieldStringValue = "patchbay-catalog.json"
                guard panel.runModal() == .OK, let url = panel.url else { return }
                try? json.write(to: url, atomically: true, encoding: .utf8)
                context.model.showToast("Exported \(url.lastPathComponent)")
            }
        },
    ] }
}
