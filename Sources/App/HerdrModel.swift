// State, UniFFI calls, and Commands for the `Herdr` place (mods & layouts):
// static capability & security auditing, structural validation, Add from source with optional `keys.json` merge,
// Check/Apply updates, on-demand `herdr-app check`, and removal.

import AppKit
import Observation
import SwiftUI

enum HerdrActiveSheet: Identifiable {
    case addSource
    case updates([HerdrUpdateView])

    var id: String {
        switch self {
        case .addSource: "herdr-add"
        case .updates: "herdr-updates"
        }
    }
}

@MainActor @Observable
final class HerdrModel {
    var items: [HerdrItemView] = []
    var selectedId: String?
    var binaryPath: String?
    var checkOutcomes: [String: HerdrCheckOutcomeView] = [:]

    var activeSheet: HerdrActiveSheet?
    var bannerError: String?
    var isWorking = false

    var mods: [HerdrItemView] {
        items.filter { $0.kind == .mod }
    }

    var layouts: [HerdrItemView] {
        items.filter { $0.kind == .layout }
    }

    var selectedItem: HerdrItemView? {
        if let selectedId, let found = items.first(where: { $0.id == selectedId }) {
            return found
        }
        return items.first
    }

    func select(_ id: String) {
        selectedId = id
        CommandMenus.refresh()
    }

    func selectAdjacent(_ delta: Int) {
        guard !items.isEmpty else { return }
        let currentIndex = selectedId.flatMap { id in items.firstIndex { $0.id == id } } ?? 0
        let nextIndex = (currentIndex + delta + items.count) % items.count
        select(items[nextIndex].id)
    }

    func reload(using app: AppModel) async {
        let filter = app.place == .herdr ? app.filterText : ""
        async let loadedItems = app.engine.listHerdr(filter: filter)
        async let loadedBin = app.engine.herdrBinaryPath()
        let (nextItems, nextBin) = await (loadedItems, loadedBin)

        items = nextItems
        binaryPath = nextBin
        if let current = selectedId, !nextItems.contains(where: { $0.id == current }) {
            selectedId = nextItems.first?.id
        } else if selectedId == nil {
            selectedId = nextItems.first?.id
        }
        CommandMenus.refresh()
    }

    func approveAudit(item: HerdrItemView, app: AppModel) async {
        guard let hash = item.contentHash else { return }
        bannerError = nil
        do {
            try await app.engine.approveLibraryAudit(approvalKey: item.approvalKey, hash: hash)
            await reload(using: app)
            await app.refreshOverview()
            app.showToast("Marked \(item.name) as reviewed")
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func revokeAudit(item: HerdrItemView, app: AppModel) async {
        bannerError = nil
        do {
            try await app.engine.revokeLibraryAudit(approvalKey: item.approvalKey)
            await reload(using: app)
            await app.refreshOverview()
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func installPatchbayMod(app: AppModel) async {
        isWorking = true
        bannerError = nil
        defer { isWorking = false }
        do {
            let summary = try await app.engine.installPatchbayHerdrMod()
            await reload(using: app)
            select("mod:patchbay")
            await app.refreshOverview()
            app.showToast(summary)
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func checkUpdates(app: AppModel) async {
        isWorking = true
        bannerError = nil
        defer { isWorking = false }
        do {
            let updates = try await app.engine.checkHerdrUpdates()
            if updates.isEmpty {
                app.showToast("All Herdr mods and layouts are up to date")
            } else {
                activeSheet = .updates(updates)
            }
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func verifyMod(name: String, app: AppModel) async {
        isWorking = true
        bannerError = nil
        defer { isWorking = false }
        do {
            let outcome = try await app.engine.verifyHerdrMod(name: name)
            checkOutcomes[name] = outcome
            app.showToast(outcome.passed ? "\(name) passed herdr-app check" : "\(name) failed herdr-app check")
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func verifyAllMods(app: AppModel) async {
        isWorking = true
        bannerError = nil
        defer { isWorking = false }
        do {
            let outcomes = try await app.engine.verifyAllHerdrMods()
            for outcome in outcomes {
                checkOutcomes[outcome.modName] = outcome
            }
            let failed = outcomes.filter { !$0.passed }.count
            if failed == 0 {
                app.showToast("All \(outcomes.count) mods passed herdr-app check")
            } else {
                app.showToast("\(failed) of \(outcomes.count) mods failed herdr-app check")
            }
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func removeItem(_ item: HerdrItemView, app: AppModel) async {
        bannerError = nil
        do {
            let msg = try await app.engine.removeHerdrItem(kind: item.kind, name: item.name)
            checkOutcomes.removeValue(forKey: item.name)
            await reload(using: app)
            await app.refreshOverview()
            app.showToast(msg)
        } catch {
            bannerError = error.localizedDescription
        }
    }
}

extension Engine {
    @concurrent func listHerdr(filter: String) async -> [HerdrItemView] {
        core.listHerdr(filter: filter)
    }

    @concurrent func herdrBinaryPath() async -> String? {
        core.herdrBinaryPath()
    }

    @concurrent func previewHerdrSource(sourceInput: String) async throws -> [HerdrDiscoveredItemView] {
        try core.previewHerdrSource(sourceInput: sourceInput)
    }

    @concurrent func installHerdrFromSource(
        sourceInput: String,
        modNames: [String],
        layoutNames: [String],
        mergeKeys: Bool
    ) async throws -> String {
        try core.installHerdrFromSource(
            sourceInput: sourceInput,
            modNames: modNames,
            layoutNames: layoutNames,
            mergeKeys: mergeKeys
        )
    }

    @concurrent func checkHerdrUpdates() async throws -> [HerdrUpdateView] {
        try core.checkHerdrUpdates()
    }

    @concurrent func applyHerdrUpdates(modNames: [String], layoutNames: [String]) async throws -> String {
        try core.applyHerdrUpdates(modNames: modNames, layoutNames: layoutNames)
    }

    @concurrent func verifyHerdrMod(name: String) async throws -> HerdrCheckOutcomeView {
        try core.verifyHerdrMod(name: name)
    }

    @concurrent func verifyAllHerdrMods() async throws -> [HerdrCheckOutcomeView] {
        try core.verifyAllHerdrMods()
    }

    @concurrent func removeHerdrItem(kind: HerdrKind, name: String) async throws -> String {
        try core.removeHerdrItem(kind: kind, name: name)
    }

    @concurrent func installPatchbayHerdrMod() async throws -> String {
        try core.installPatchbayHerdrMod()
    }
}

@MainActor
enum HerdrCommandSet {
    static var commands: [AppCommand] { [
        AppCommand(
            id: "herdr.add",
            name: "Add Herdr Mods or Layouts…",
            place: MenuPlace(spot: .herdr, section: 0),
            keywords: ["install", "herdr", "mod", "layout", "github"],
            symbol: "plus"
        ) { context in
            context.model.place = .herdr
            context.model.herdr.activeSheet = .addSource
        },
        AppCommand(
            id: "herdr.install-patchbay",
            name: "Install Patchbay Herdr Mod",
            place: MenuPlace(spot: .herdr, section: 0),
            keywords: ["install", "herdr", "mod", "plugin", "patchbay", "self", "bundled"],
            symbol: "square.and.arrow.down",
            isEnabled: { !$0.model.herdr.isWorking }
        ) { context in
            context.model.place = .herdr
            Task { await context.model.herdr.installPatchbayMod(app: context.model) }
        },
        AppCommand(
            id: "herdr.check-updates",
            name: "Check for Herdr Updates",
            place: MenuPlace(spot: .herdr, section: 0),
            keywords: ["update", "herdr", "mod", "layout"],
            symbol: "arrow.triangle.2.circlepath"
        ) { context in
            context.model.place = .herdr
            Task { await context.model.herdr.checkUpdates(app: context.model) }
        },
        AppCommand(
            id: "herdr.verify",
            name: "Run herdr-app check",
            place: MenuPlace(spot: .herdr, section: 1),
            keywords: ["verify", "check", "herdr", "mod"],
            inRowMenu: true,
            symbol: "checkmark.circle",
            isEnabled: {
                guard $0.model.place == .herdr,
                      let item = $0.model.herdr.selectedItem
                else { return false }
                return item.kind == .mod && !$0.model.herdr.isWorking
            }
        ) { context in
            guard let item = context.model.herdr.selectedItem, item.kind == .mod else { return }
            Task { await context.model.herdr.verifyMod(name: item.name, app: context.model) }
        },
        AppCommand(
            id: "herdr.verify-all",
            name: "Run herdr-app check on All Mods",
            place: MenuPlace(spot: .herdr, section: 1),
            keywords: ["verify", "check", "herdr", "mods"],
            isEnabled: {
                !$0.model.herdr.mods.isEmpty && !$0.model.herdr.isWorking
            }
        ) { context in
            context.model.place = .herdr
            Task { await context.model.herdr.verifyAllMods(app: context.model) }
        },
        AppCommand(
            id: "herdr.approve",
            name: "Mark Findings Reviewed",
            place: MenuPlace(spot: .herdr, section: 2),
            keywords: ["audit", "approve", "security", "herdr"],
            inRowMenu: true,
            symbol: "checkmark.shield",
            isEnabled: {
                guard $0.model.place == .herdr,
                      let item = $0.model.herdr.selectedItem
                else { return false }
                return item.unapprovedWarningCount > 0 && item.contentHash != nil
            }
        ) { context in
            guard let item = context.model.herdr.selectedItem else { return }
            Task { await context.model.herdr.approveAudit(item: item, app: context.model) }
        },
        AppCommand(
            id: "herdr.remove",
            name: "Remove Herdr Item",
            place: MenuPlace(spot: .herdr, section: 2),
            keywords: ["delete", "uninstall", "herdr", "mod", "layout"],
            inRowMenu: true,
            symbol: "trash",
            isEnabled: {
                guard $0.model.place == .herdr,
                      let item = $0.model.herdr.selectedItem
                else { return false }
                return item.keeper == .managed
            }
        ) { context in
            guard let item = context.model.herdr.selectedItem, item.keeper == .managed else { return }
            Task { await context.model.herdr.removeItem(item, app: context.model) }
        },
    ] }
}
