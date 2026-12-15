// State, UniFFI calls, and Commands for the `Library` places (`Skills`, `Agents`, `Instructions`):
// line-grouped audit approvals, interactive client symlinks vs. read-only store readers, Add from source,
// Check/Apply updates, Take Over, and removal.

import AppKit
import Observation
import SwiftUI

enum LibraryActiveSheet: Identifiable {
    case addSource(LibraryKind)
    case updates(LibraryKind, [LibraryUpdateView])

    var id: String {
        switch self {
        case .addSource(let kind): "add-\(kind)"
        case .updates(let kind, _): "updates-\(kind)"
        }
    }
}

@MainActor @Observable
final class LibraryModel {
    var skills: [LibraryItemView] = []
    var agents: [LibraryItemView] = []
    var instructions: [LibraryItemView] = []

    var selectedSkillId: String?
    var selectedAgentId: String?
    var selectedInstructionId: String?

    var activeSheet: LibraryActiveSheet?
    var bannerError: String?
    var isWorking = false

    func items(for kind: LibraryKind) -> [LibraryItemView] {
        switch kind {
        case .skill: skills
        case .agent: agents
        case .instruction: instructions
        }
    }

    func selectedItem(for kind: LibraryKind) -> LibraryItemView? {
        let list = items(for: kind)
        let id = selectedId(for: kind)
        return id.flatMap { wanted in list.first { $0.id == wanted } } ?? list.first
    }

    func selectedId(for kind: LibraryKind) -> String? {
        switch kind {
        case .skill: selectedSkillId
        case .agent: selectedAgentId
        case .instruction: selectedInstructionId
        }
    }

    func select(_ id: String, for kind: LibraryKind) {
        switch kind {
        case .skill: selectedSkillId = id
        case .agent: selectedAgentId = id
        case .instruction: selectedInstructionId = id
        }
        CommandMenus.refresh()
    }

    func selectAdjacent(_ delta: Int, for kind: LibraryKind) {
        let list = items(for: kind)
        guard !list.isEmpty else { return }
        let currentId = selectedId(for: kind)
        let currentIndex = currentId.flatMap { id in list.firstIndex { $0.id == id } } ?? 0
        let nextIndex = (currentIndex + delta + list.count) % list.count
        select(list[nextIndex].id, for: kind)
    }

    func reload(using app: AppModel) async {
        let filterSkills = app.place == .skills ? app.filterText : ""
        let filterAgents = app.place == .agents ? app.filterText : ""
        let filterInstructions = app.place == .instructions ? app.filterText : ""

        async let s = app.engine.listLibrary(kind: .skill, filter: filterSkills)
        async let a = app.engine.listLibrary(kind: .agent, filter: filterAgents)
        async let i = app.engine.listLibrary(kind: .instruction, filter: filterInstructions)
        let (nextSkills, nextAgents, nextInstructions) = await (s, a, i)

        skills = nextSkills
        agents = nextAgents
        instructions = nextInstructions

        syncSelection(&selectedSkillId, in: nextSkills)
        syncSelection(&selectedAgentId, in: nextAgents)
        syncSelection(&selectedInstructionId, in: nextInstructions)
        CommandMenus.refresh()
    }

    private func syncSelection(_ selected: inout String?, in list: [LibraryItemView]) {
        if let current = selected, !list.contains(where: { $0.id == current }) {
            selected = list.first?.id
        } else if selected == nil {
            selected = list.first?.id
        }
    }

    func setSkillClientLinked(folder: String, clientSlug: String, linked: Bool, app: AppModel) async {
        do {
            try await app.engine.setSkillClientLinked(folder: folder, clientSlug: clientSlug, linked: linked)
            await reload(using: app)
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func approveAudit(item: LibraryItemView, app: AppModel) async {
        guard let hash = item.contentHash else { return }
        do {
            try await app.engine.approveLibraryAudit(approvalKey: item.approvalKey, hash: hash)
            await reload(using: app)
            await app.refreshOverview()
            app.showToast("Marked \(item.name) as reviewed")
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func revokeAudit(item: LibraryItemView, app: AppModel) async {
        do {
            try await app.engine.revokeLibraryAudit(approvalKey: item.approvalKey)
            await reload(using: app)
            await app.refreshOverview()
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func takeOverSkill(folder: String, app: AppModel) async {
        isWorking = true
        defer { isWorking = false }
        do {
            let msg = try await app.engine.takeOverSkill(folder: folder)
            await reload(using: app)
            app.showToast(msg)
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func takeOverAllSkills(app: AppModel) async {
        isWorking = true
        defer { isWorking = false }
        do {
            let msg = try await app.engine.takeOverAllSkills()
            await reload(using: app)
            app.showToast(msg)
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func removeItem(_ item: LibraryItemView, force: Bool, app: AppModel) async {
        do {
            let msg = try await app.engine.removeLibraryItem(
                kind: item.kind,
                nameOrFolder: item.folderOrKey,
                force: force
            )
            await reload(using: app)
            await app.refreshOverview()
            app.showToast(msg)
        } catch {
            bannerError = error.localizedDescription
        }
    }

    func checkUpdates(for kind: LibraryKind, app: AppModel) async {
        isWorking = true
        defer { isWorking = false }
        do {
            let updates = try await app.engine.checkLibraryUpdates(kind: kind)
            if updates.isEmpty {
                app.showToast("Everything is up to date")
            } else {
                activeSheet = .updates(kind, updates)
            }
        } catch {
            bannerError = error.localizedDescription
        }
    }
}

extension Engine {
    @concurrent func listLibrary(kind: LibraryKind, filter: String) async -> [LibraryItemView] {
        core.listLibrary(kind: kind, filter: filter)
    }

    @concurrent func setSkillClientLinked(folder: String, clientSlug: String, linked: Bool) async throws {
        try core.setSkillClientLinked(folder: folder, clientSlug: clientSlug, linked: linked)
    }

    @concurrent func approveLibraryAudit(approvalKey: String, hash: String) async throws {
        try core.approveLibraryAudit(approvalKey: approvalKey, hash: hash)
    }

    @concurrent func revokeLibraryAudit(approvalKey: String) async throws {
        try core.revokeLibraryAudit(approvalKey: approvalKey)
    }

    @concurrent func previewLibrarySource(
        kind: LibraryKind,
        sourceInput: String
    ) async throws -> [DiscoveredSourceItemView] {
        try core.previewLibrarySource(kind: kind, sourceInput: sourceInput)
    }

    @concurrent func installLibraryFromSource(
        kind: LibraryKind,
        sourceInput: String,
        selectedNames: [String]
    ) async throws -> String {
        try core.installLibraryFromSource(kind: kind, sourceInput: sourceInput, selectedNames: selectedNames)
    }

    @concurrent func checkLibraryUpdates(kind: LibraryKind) async throws -> [LibraryUpdateView] {
        try core.checkLibraryUpdates(kind: kind)
    }

    @concurrent func applyLibraryUpdates(kind: LibraryKind, selectedNames: [String]) async throws -> String {
        try core.applyLibraryUpdates(kind: kind, selectedNames: selectedNames)
    }

    @concurrent func takeOverSkill(folder: String) async throws -> String {
        try core.takeOverSkill(folder: folder)
    }

    @concurrent func takeOverAllSkills() async throws -> String {
        try core.takeOverAllSkills()
    }

    @concurrent func removeLibraryItem(
        kind: LibraryKind,
        nameOrFolder: String,
        force: Bool
    ) async throws -> String {
        try core.removeLibraryItem(kind: kind, nameOrFolder: nameOrFolder, force: force)
    }
}

@MainActor
enum LibraryCommandSet {
    static var commands: [AppCommand] { [
        AppCommand(
            id: "skills.add",
            name: "Add Skills…",
            place: MenuPlace(spot: .library, section: 0),
            keywords: ["install", "github", "skill"],
            symbol: "plus"
        ) { context in
            context.model.place = .skills
            context.model.library.activeSheet = .addSource(.skill)
        },
        AppCommand(
            id: "agents.add",
            name: "Add Agents…",
            place: MenuPlace(spot: .library, section: 0),
            keywords: ["install", "agent", "definition"],
            symbol: "plus"
        ) { context in
            context.model.place = .agents
            context.model.library.activeSheet = .addSource(.agent)
        },
        AppCommand(
            id: "instructions.add",
            name: "Add Instructions…",
            place: MenuPlace(spot: .library, section: 0),
            keywords: ["install", "rules", "instructions"],
            symbol: "plus"
        ) { context in
            context.model.place = .instructions
            context.model.library.activeSheet = .addSource(.instruction)
        },
        AppCommand(
            id: "library.check-updates",
            name: "Check Library for Updates",
            place: MenuPlace(spot: .library, section: 1),
            keywords: ["update", "skills", "agents", "instructions"],
            symbol: "arrow.triangle.2.circlepath"
        ) { context in
            let kind: LibraryKind = switch context.model.place {
            case .agents: .agent
            case .instructions: .instruction
            default: .skill
            }
            Task { await context.model.library.checkUpdates(for: kind, app: context.model) }
        },
        AppCommand(
            id: "skills.take-over-all",
            name: "Move Unmanaged Skills to Store",
            place: MenuPlace(spot: .library, section: 1),
            keywords: ["take over", "store", "symlink"],
            isEnabled: { $0.model.library.skills.contains(where: \.canTakeOver) }
        ) { context in
            Task { await context.model.library.takeOverAllSkills(app: context.model) }
        },
        AppCommand(
            id: "library.approve",
            name: "Mark Findings Reviewed",
            place: MenuPlace(spot: .library, section: 2),
            keywords: ["audit", "approve", "security"],
            inRowMenu: true,
            symbol: "checkmark.shield",
            isEnabled: {
                guard let kind = libraryKind(for: $0.model.place),
                      let item = $0.model.library.selectedItem(for: kind)
                else { return false }
                return item.unapprovedFindingCount > 0 && item.contentHash != nil
            }
        ) { context in
            guard let kind = libraryKind(for: context.model.place),
                  let item = context.model.library.selectedItem(for: kind)
            else { return }
            Task { await context.model.library.approveAudit(item: item, app: context.model) }
        },
        AppCommand(
            id: "library.remove",
            name: "Remove from Library",
            place: MenuPlace(spot: .library, section: 2),
            keywords: ["delete", "uninstall"],
            inRowMenu: true,
            symbol: "trash",
            isEnabled: {
                guard let kind = libraryKind(for: $0.model.place) else { return false }
                return $0.model.library.selectedItem(for: kind) != nil
            }
        ) { context in
            guard let kind = libraryKind(for: context.model.place),
                  let item = context.model.library.selectedItem(for: kind)
            else { return }
            Task { await context.model.library.removeItem(item, force: false, app: context.model) }
        },
    ] }

    private static func libraryKind(for place: Place) -> LibraryKind? {
        switch place {
        case .skills: .skill
        case .agents: .agent
        case .instructions: .instruction
        default: nil
        }
    }
}
