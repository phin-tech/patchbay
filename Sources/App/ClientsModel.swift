// State, UniFFI calls, and Commands for the `Clients` place: client detection, connection toggles, profile and
// custom server selection, 3-stop endpoint layout, and Take Over of unmanaged servers.

import AppKit
import Observation
import SwiftUI

@MainActor @Observable
final class ClientsModel {
    var clients: [ClientRowView] = []
    var profiles: [ProfileOptionView] = []
    var availableServers: [String] = []
    var selectedSlug: String?
    var bannerError: String?
    var isWorking = false

    var selectedClient: ClientRowView? {
        guard let selectedSlug else { return clients.first(where: \.detected) ?? clients.first }
        return clients.first { $0.slug == selectedSlug } ?? clients.first(where: \.detected) ?? clients.first
    }

    var installedClients: [ClientRowView] {
        clients.filter(\.detected)
    }

    var notFoundClients: [ClientRowView] {
        clients.filter { !$0.detected }
    }

    func reload(using app: AppModel) async {
        let filter = app.place == .clients ? app.filterText : ""
        let snap = await app.engine.listClients(filter: filter)
        clients = snap.clients
        profiles = snap.profiles
        availableServers = snap.availableServers

        if let current = selectedSlug, !snap.clients.contains(where: { $0.slug == current }) {
            selectedSlug = snap.clients.first(where: \.detected)?.slug ?? snap.clients.first?.slug
        } else if selectedSlug == nil {
            selectedSlug = snap.clients.first(where: \.detected)?.slug ?? snap.clients.first?.slug
        }
        CommandMenus.refresh()
    }

    func selectClient(_ slug: String) {
        selectedSlug = slug
        CommandMenus.refresh()
    }

    func selectAdjacent(_ delta: Int) {
        guard !clients.isEmpty else { return }
        let ordered = installedClients + notFoundClients
        let currentIndex = selectedSlug.flatMap { slug in ordered.firstIndex { $0.slug == slug } } ?? 0
        let nextIndex = (currentIndex + delta + ordered.count) % ordered.count
        selectedSlug = ordered[nextIndex].slug
        CommandMenus.refresh()
    }

    func connect(_ slug: String, app: AppModel, registerUndo: Bool = true) async {
        isWorking = true
        defer { isWorking = false }
        do {
            try await app.engine.connectClient(slug: slug)
            await reload(using: app)
            await app.refreshOverview()
            let undoAction: @MainActor () async -> Void = {
                await self.disconnect(slug, app: app, registerUndo: false)
            }
            let redoAction: @MainActor () async -> Void = {
                await self.connect(slug, app: app, registerUndo: false)
            }
            if registerUndo {
                app.registerUndo("Connect \(clientName(slug))", undo: undoAction, redo: redoAction)
            }
            app.showToast("Connected \(clientName(slug))", undoTitle: registerUndo ? "Undo" : nil, undo: registerUndo ? undoAction : nil)
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func disconnect(_ slug: String, app: AppModel, registerUndo: Bool = true) async {
        isWorking = true
        defer { isWorking = false }
        do {
            try await app.engine.disconnectClient(slug: slug)
            await reload(using: app)
            await app.refreshOverview()
            let undoAction: @MainActor () async -> Void = {
                await self.connect(slug, app: app, registerUndo: false)
            }
            let redoAction: @MainActor () async -> Void = {
                await self.disconnect(slug, app: app, registerUndo: false)
            }
            if registerUndo {
                app.registerUndo("Disconnect \(clientName(slug))", undo: undoAction, redo: redoAction)
            }
            app.showToast("Disconnected \(clientName(slug))", undoTitle: registerUndo ? "Undo" : nil, undo: registerUndo ? undoAction : nil)
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func setProfile(_ slug: String, profileName: String, app: AppModel) async {
        do {
            try await app.engine.setClientProfile(slug: slug, profileName: profileName)
            await reload(using: app)
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func setCustomServers(_ slug: String, servers: [String], app: AppModel) async {
        do {
            try await app.engine.setClientCustomServers(slug: slug, servers: servers)
            await reload(using: app)
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func setLayout(_ slug: String, layout: ClientLayoutMode, app: AppModel, registerUndo: Bool = true) async {
        let previousLayout = clients.first { $0.slug == slug }?.layout ?? .oneEntry
        do {
            try await app.engine.setClientLayout(slug: slug, layout: layout)
            await reload(using: app)
            if registerUndo && previousLayout != layout {
                let undoAction: @MainActor () async -> Void = {
                    await self.setLayout(slug, layout: previousLayout, app: app, registerUndo: false)
                }
                let redoAction: @MainActor () async -> Void = {
                    await self.setLayout(slug, layout: layout, app: app, registerUndo: false)
                }
                app.registerUndo("Change \(clientName(slug)) Layout", undo: undoAction, redo: redoAction)
                app.showToast("Updated \(clientName(slug)) layout", undoTitle: "Undo", undo: undoAction)
            }
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func takeOver(_ slug: String, app: AppModel) async {
        isWorking = true
        defer { isWorking = false }
        do {
            let msg = try await app.engine.takeOverClientServers(slug: slug)
            await reload(using: app)
            await app.servers.reload(using: app)
            await app.refreshOverview()
            app.showToast(msg)
        } catch {
            bannerError = error.localizedDescription
        }
    }

    private func clientName(_ slug: String) -> String {
        clients.first { $0.slug == slug }?.name ?? slug
    }
}

extension Engine {
    @concurrent func listClients(filter: String) async -> ClientsSnapshotView {
        core.listClients(filter: filter)
    }

    @concurrent func connectClient(slug: String) async throws {
        try core.connectClient(slug: slug)
    }

    @concurrent func disconnectClient(slug: String) async throws {
        try core.disconnectClient(slug: slug)
    }

    @concurrent func setClientProfile(slug: String, profileName: String) async throws {
        try core.setClientProfile(slug: slug, profileName: profileName)
    }

    @concurrent func setClientCustomServers(slug: String, servers: [String]) async throws {
        try core.setClientCustomServers(slug: slug, servers: servers)
    }

    @concurrent func setClientLayout(slug: String, layout: ClientLayoutMode) async throws {
        try core.setClientLayout(slug: slug, layout: layout)
    }

    @concurrent func takeOverClientServers(slug: String) async throws -> String {
        try core.takeOverClientServers(slug: slug)
    }
}

@MainActor
enum ClientsCommandSet {
    static var commands: [AppCommand] { [
        AppCommand(
            id: "clients.connect",
            name: "Connect Client",
            place: MenuPlace(spot: .clients, section: 0),
            keywords: ["connect", "gateway", "mcp"],
            inRowMenu: true,
            symbol: "bolt.fill",
            isEnabled: {
                guard $0.model.place == .clients, let client = $0.model.clients.selectedClient else { return false }
                return !client.connected
            }
        ) { context in
            guard let client = context.model.clients.selectedClient else { return }
            Task { await context.model.clients.connect(client.slug, app: context.model) }
        },
        AppCommand(
            id: "clients.disconnect",
            name: "Disconnect Client",
            place: MenuPlace(spot: .clients, section: 0),
            keywords: ["disconnect", "remove"],
            inRowMenu: true,
            symbol: "bolt.slash",
            isEnabled: {
                guard $0.model.place == .clients, let client = $0.model.clients.selectedClient else { return false }
                return client.connected
            }
        ) { context in
            guard let client = context.model.clients.selectedClient else { return }
            Task { await context.model.clients.disconnect(client.slug, app: context.model) }
        },
        AppCommand(
            id: "clients.take-over",
            name: "Take Over Client Servers…",
            place: MenuPlace(spot: .clients, section: 1),
            keywords: ["import", "adopt", "servers"],
            inRowMenu: true,
            symbol: "arrow.down.doc",
            isEnabled: {
                guard $0.model.place == .clients, let client = $0.model.clients.selectedClient else { return false }
                return !client.unmanagedServers.isEmpty
            }
        ) { context in
            guard let client = context.model.clients.selectedClient else { return }
            Task { await context.model.clients.takeOver(client.slug, app: context.model) }
        },
    ] }
}
