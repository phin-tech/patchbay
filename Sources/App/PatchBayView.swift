// Full-bleed machined-aluminum `PatchBayView` (`docs/visual-design.md` §5.2):
// Bead-blasted silver (Light) / black-anodized (Dark) faceplates, silkscreened legends with etched keycaps,
// compact `1-endpoint ▾` layout menu, 28x28pt TRS jacks, Verlet catenary studio cables (`patchbay_core::strand`)
// driven by a motion-only `TimelineView`, 140ms hover isolation + HUD tag, and keyboard/VoiceOver parity.

import SwiftUI

enum RackHoverTarget: Equatable {
    case client(String)
    case server(String)
    case skill(String)
    case cable(String)
}

@MainActor @Observable
final class PatchBayModel {
    var snapshot: RackSnapshotView?
    var simulations: [String: StrandSimulation] = [:]
    var jackCenters: [String: CGPoint] = [:]
    var hovered: RackHoverTarget?
    var draggingFromClient: String?
    var draggingFromJackId: String?
    var dragLocation: CGPoint?
    var allStill = true
    var lastFrameDate: Date?
    var error: String?

    func reload(using app: AppModel) async {
        let snap = await app.engine.rackSnapshot()
        snapshot = snap
        syncSimulations(for: snap, settledImmediately: Driver.isDriving)
    }

    func syncSimulations(for snap: RackSnapshotView, settledImmediately: Bool) {
        let activeIds = Set(snap.cables.map(\.id))
        simulations = simulations.filter { activeIds.contains($0.key) }

        var moving = false
        for cable in snap.cables {
            guard let from = sourceJackCenter(for: cable),
                  let to = targetJackCenter(for: cable)
            else { continue }

            if let existing = simulations[cable.id] {
                existing.pin(fromX: Float(from.x), fromY: Float(from.y), toX: Float(to.x), toY: Float(to.y))
                if settledImmediately {
                    existing.settle()
                }
                if !existing.isStill() { moving = true }
            } else {
                let sim = StrandSimulation(
                    fromX: Float(from.x),
                    fromY: Float(from.y),
                    toX: Float(to.x),
                    toY: Float(to.y),
                    settled: settledImmediately
                )
                simulations[cable.id] = sim
                if !sim.isStill() { moving = true }
            }
        }
        allStill = !moving
    }

    func stepMotion(date: Date, reduceMotion: Bool) {
        if reduceMotion || Driver.isDriving {
            for sim in simulations.values where !sim.isStill() {
                sim.settle()
            }
            allStill = true
            lastFrameDate = date
            return
        }
        let dt = lastFrameDate.map { Float(min(date.timeIntervalSince($0), 0.05)) } ?? Float(1.0 / 60.0)
        lastFrameDate = date
        var anyMoving = false
        for sim in simulations.values {
            if !sim.stepDt(dtSeconds: max(dt, 1.0 / 120.0)) {
                anyMoving = true
            }
        }
        allStill = !anyMoving
    }

    func sourceJackCenter(for cable: RackCableView) -> CGPoint? {
        switch cable.kind {
        case .serverPatched:
            jackCenters["client:\(cable.clientSlug):server:\(cable.targetId)"]
                ?? jackCenters["client:\(cable.clientSlug)"]
        case .skillPatched, .skillHardWired:
            jackCenters["client:\(cable.clientSlug):skill"]
                ?? jackCenters["client:\(cable.clientSlug)"]
        }
    }

    func targetJackCenter(for cable: RackCableView) -> CGPoint? {
        switch cable.kind {
        case .serverPatched:
            jackCenters["server:\(cable.targetId)"]
        case .skillPatched, .skillHardWired:
            jackCenters["skill:\(cable.targetId)"]
        }
    }

    func toggleServerCable(clientSlug: String, serverName: String, app: AppModel, registerUndo: Bool = true) async {
        do {
            let patched = try await app.engine.toggleServerCable(clientSlug: clientSlug, serverName: serverName)
            await reload(using: app)
            await app.clients.reload(using: app)
            await app.refreshOverview()
            if registerUndo {
                let undoAction: @MainActor () async -> Void = {
                    await self.toggleServerCable(clientSlug: clientSlug, serverName: serverName, app: app, registerUndo: false)
                }
                let redoAction: @MainActor () async -> Void = {
                    await self.toggleServerCable(clientSlug: clientSlug, serverName: serverName, app: app, registerUndo: false)
                }
                app.registerUndo(patched ? "Patch \(serverName)" : "Unplug \(serverName)", undo: undoAction, redo: redoAction)
                app.showToast(patched ? "Patched \(serverName)" : "Unplugged \(serverName)", undoTitle: "Undo", undo: undoAction)
            }
        } catch {
            self.error = error.localizedDescription
        }
    }

    func toggleSkillCable(clientSlug: String, skillFolder: String, app: AppModel, registerUndo: Bool = true) async {
        do {
            let linked = try await app.engine.toggleSkillCable(clientSlug: clientSlug, skillFolder: skillFolder)
            await reload(using: app)
            await app.library.reload(using: app)
            if registerUndo {
                let undoAction: @MainActor () async -> Void = {
                    await self.toggleSkillCable(clientSlug: clientSlug, skillFolder: skillFolder, app: app, registerUndo: false)
                }
                let redoAction: @MainActor () async -> Void = {
                    await self.toggleSkillCable(clientSlug: clientSlug, skillFolder: skillFolder, app: app, registerUndo: false)
                }
                app.registerUndo(linked ? "Patch \(skillFolder)" : "Unplug \(skillFolder)", undo: undoAction, redo: redoAction)
                app.showToast(linked ? "Patched \(skillFolder)" : "Unplugged \(skillFolder)", undoTitle: "Undo", undo: undoAction)
            }
        } catch {
            self.error = error.localizedDescription
        }
    }
}

extension Engine {
    @concurrent func rackSnapshot() async -> RackSnapshotView {
        core.rackSnapshot()
    }

    @concurrent func toggleServerCable(clientSlug: String, serverName: String) async throws -> Bool {
        try core.toggleServerCable(clientSlug: clientSlug, serverName: serverName)
    }

    @concurrent func toggleSkillCable(clientSlug: String, skillFolder: String) async throws -> Bool {
        try core.toggleSkillCable(clientSlug: clientSlug, skillFolder: skillFolder)
    }
}

struct PatchBayView: View {
    @Bindable var model: AppModel
    @Bindable var rack: PatchBayModel

    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let finish = RackPalette.finish(for: colorScheme)
        let snap = rack.snapshot

        ZStack {
            // Recessed studio rack cavity kept below the unified toolbar safe area so Light Mode keeps clean native
            // toolbar contrast.
            finish.cavity

            HStack(spacing: 0) {
                RackRailStrip(finish: finish)
                ScrollView {
                    if let snap {
                        ZStack(alignment: .topLeading) {
                            HStack(alignment: .top, spacing: 0) {
                                // Left column: AI Clients
                                VStack(alignment: .leading, spacing: 10) {
                                    RackColumnHeading(title: "CLIENTS", finish: finish)
                                    ForEach(snap.clients, id: \.slug) { client in
                                        ClientModuleFaceplate(
                                            client: client,
                                            snap: snap,
                                            finish: finish,
                                            model: model,
                                            rack: rack
                                        )
                                    }
                                    if snap.clients.isEmpty {
                                        Text("No AI clients detected yet.")
                                            .font(.system(size: 12))
                                            .foregroundStyle(finish.printSecondary)
                                            .padding(12)
                                    }
                                }
                                .frame(width: 248, alignment: .topLeading)

                                Spacer(minLength: 140)

                                // Right column: MCP Servers & Shared Skills
                                VStack(alignment: .leading, spacing: 18) {
                                    if snap.showServers {
                                        VStack(alignment: .leading, spacing: 10) {
                                            RackColumnHeading(title: "MCP SERVERS", finish: finish)
                                            ForEach(snap.servers, id: \.name) { server in
                                                ServerModuleFaceplate(
                                                    server: server,
                                                    snap: snap,
                                                    finish: finish,
                                                    model: model,
                                                    rack: rack
                                                )
                                            }
                                            if snap.servers.isEmpty {
                                                Text("No enabled servers.")
                                                    .font(.system(size: 12))
                                                    .foregroundStyle(finish.printSecondary)
                                                    .padding(12)
                                            }
                                        }
                                    }

                                    if snap.showSkills {
                                        VStack(alignment: .leading, spacing: 10) {
                                            RackColumnHeading(title: "SKILLS", finish: finish)
                                            ForEach(snap.skills, id: \.folder) { skill in
                                                SkillModuleFaceplate(
                                                    skill: skill,
                                                    snap: snap,
                                                    finish: finish,
                                                    model: model,
                                                    rack: rack
                                                )
                                            }
                                            if snap.skills.isEmpty {
                                                Text("No skills in store.")
                                                    .font(.system(size: 12))
                                                    .foregroundStyle(finish.printSecondary)
                                                    .padding(12)
                                            }
                                        }
                                    }
                                }
                                .frame(width: 256, alignment: .topLeading)
                            }
                            .padding(.horizontal, 22)
                            .padding(.top, 20)
                            .padding(.bottom, 76)

                            // Studio cables overlay rendered in `Canvas` with motion-only `TimelineView`.
                            RackCablesOverlay(rack: rack, snap: snap, model: model, reduceMotion: reduceMotion)
                        }
                        .coordinateSpace(name: "patchbay-rack")
                        .onPreferenceChange(JackCentersKey.self) { centers in
                            rack.jackCenters = centers
                            rack.syncSimulations(for: snap, settledImmediately: reduceMotion || Driver.isDriving)
                        }
                    }
                }
                RackRailStrip(finish: finish)
            }

            if let hoveredCable = hoveredCableView(in: snap) {
                VStack {
                    Spacer()
                    RackHoverHudTag(cable: hoveredCable, clients: snap?.clients ?? [])
                        .padding(.bottom, 16)
                }
                .allowsHitTesting(false)
            }
        }
        .task {
            await rack.reload(using: model)
        }
    }

    private func hoveredCableView(in snap: RackSnapshotView?) -> RackCableView? {
        guard case .cable(let id) = rack.hovered else { return nil }
        return snap?.cables.first { $0.id == id }
    }
}

private struct RackRailStrip: View {
    let finish: RackPalette.Finish

    var body: some View {
        Rectangle()
            .fill(finish.rail)
            .frame(width: 14)
            .overlay(alignment: .leading) {
                Rectangle().fill(finish.specularEdge).frame(width: 1)
            }
            .overlay(alignment: .trailing) {
                Rectangle().fill(finish.panelBorder).frame(width: 1)
            }
    }
}

private struct RackColumnHeading: View {
    let title: String
    let finish: RackPalette.Finish

    var body: some View {
        Text(title)
            .font(.system(size: 10.5, weight: .semibold, design: .monospaced))
            .tracking(1.1)
            .foregroundStyle(finish.cavityHeading)
            .padding(.horizontal, 4)
    }
}

private struct ClientModuleFaceplate: View {
    let client: RackClientView
    let snap: RackSnapshotView
    let finish: RackPalette.Finish
    let model: AppModel
    @Bindable var rack: PatchBayModel

    var body: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 7) {
                    KeycapBadge(label: client.keycap, finish: finish)
                    Text(verbatim: client.name)
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(finish.printPrimary)
                        .lineLimit(1)
                    Circle()
                        .fill(client.connected ? StatusPalette.running : finish.printSecondary.opacity(0.35))
                        .frame(width: 6, height: 6)
                    Spacer(minLength: 4)
                    Toggle(
                        "Power \(client.name)",
                        isOn: Binding(
                            get: { client.connected },
                            set: { on in
                                Task {
                                    if on {
                                        await model.clients.connect(client.slug, app: model)
                                    } else {
                                        await model.clients.disconnect(client.slug, app: model)
                                    }
                                    await rack.reload(using: model)
                                }
                            }
                        )
                    )
                    .labelsHidden()
                    .toggleStyle(.switch)
                    .controlSize(.mini)
                    .help(client.connected ? "Disconnect \(client.name)" : "Connect \(client.name)")
                }

                // Compact 1-stop selector replacing the old 3-button layout stack (`docs/visual-design.md` §5.2).
                Menu {
                    Button("Single Entry (patchbay)") {
                        Task {
                            await model.clients.setLayout(client.slug, layout: .oneEntry, app: model)
                            await rack.reload(using: model)
                        }
                    }
                    Button("Per Server (patchbay-<server>)") {
                        Task {
                            await model.clients.setLayout(client.slug, layout: .perServer, app: model)
                            await rack.reload(using: model)
                        }
                    }
                    Button("Compact (search + call)") {
                        Task {
                            await model.clients.setLayout(client.slug, layout: .compact, app: model)
                            await rack.reload(using: model)
                        }
                    }
                } label: {
                    Text(verbatim: client.layoutCaption)
                        .font(.system(size: 10.5, weight: .medium))
                        .foregroundStyle(finish.printSecondary)
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
            }

            // Per-connection numbered jacks so cables fan out cleanly and every jack toggles its exact pair.
            VStack(spacing: 2) {
                if snap.showServers {
                    ForEach(Array(snap.servers.enumerated()), id: \.element.name) { idx, server in
                        let patched = client.connectedServers.contains(server.name)
                        let clientIdx = client.keycap.utf8.first.map(Int.init) ?? 0
                        let jackId = "client:\(client.slug):server:\(server.name)"
                        JackPortView(
                            jackId: jackId,
                            patched: patched,
                            leadColor: RackPalette.leadColor(at: clientIdx + idx),
                            finish: finish,
                            badge: server.keycap
                        )
                        .onTapGesture {
                            Task {
                                await rack.toggleServerCable(clientSlug: client.slug, serverName: server.name, app: model)
                            }
                        }
                        .gesture(
                            DragGesture(minimumDistance: 5, coordinateSpace: .named("patchbay-rack"))
                                .onChanged { value in
                                    rack.draggingFromClient = client.slug
                                    rack.draggingFromJackId = jackId
                                    rack.dragLocation = value.location
                                }
                                .onEnded { value in
                                    rack.draggingFromClient = nil
                                    rack.draggingFromJackId = nil
                                    rack.dragLocation = nil
                                    completeDrag(fromClient: client.slug, dropPoint: value.location)
                                }
                        )
                        .help("\(client.name) ↔ \(server.name)")
                    }
                }
                if snap.showSkills {
                    let hasSkillCable = snap.cables.contains {
                        $0.clientSlug == client.slug && ($0.kind == .skillPatched || $0.kind == .skillHardWired)
                    }
                    let skillJackId = "client:\(client.slug):skill"
                    JackPortView(
                        jackId: skillJackId,
                        patched: hasSkillCable,
                        leadColor: RackPalette.hardWiredLead,
                        finish: finish,
                        badge: "S"
                    )
                    .gesture(
                        DragGesture(minimumDistance: 5, coordinateSpace: .named("patchbay-rack"))
                            .onChanged { value in
                                rack.draggingFromClient = client.slug
                                rack.draggingFromJackId = skillJackId
                                rack.dragLocation = value.location
                            }
                            .onEnded { value in
                                rack.draggingFromClient = nil
                                rack.draggingFromJackId = nil
                                rack.dragLocation = nil
                                completeDrag(fromClient: client.slug, dropPoint: value.location)
                            }
                    )
                    .help("Drag to a skill jack to patch or unplug")
                }
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .background(faceplateBackground(finish: finish))
        .onHover { inside in
            rack.hovered = inside ? .client(client.slug) : (rack.hovered == .client(client.slug) ? nil : rack.hovered)
        }
        .focusable()
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(client.name), \(client.connected ? "connected" : "not connected")")
        .accessibilityActions {
            ForEach(snap.servers, id: \.name) { server in
                let isPatched = client.connectedServers.contains(server.name)
                Button(isPatched ? "Unplug from \(server.name)" : "Patch to \(server.name)") {
                    Task { await rack.toggleServerCable(clientSlug: client.slug, serverName: server.name, app: model) }
                }
            }
        }
    }

    private func completeDrag(fromClient slug: String, dropPoint: CGPoint) {
        let hitRadius: CGFloat = 26
        for (id, center) in rack.jackCenters {
            let dist = hypot(center.x - dropPoint.x, center.y - dropPoint.y)
            guard dist <= hitRadius else { continue }
            if let serverName = id.stripPrefix("server:") {
                Task { await rack.toggleServerCable(clientSlug: slug, serverName: serverName, app: model) }
                return
            }
            if let skillFolder = id.stripPrefix("skill:") {
                Task { await rack.toggleSkillCable(clientSlug: slug, skillFolder: skillFolder, app: model) }
                return
            }
        }
    }
}

private struct ServerModuleFaceplate: View {
    let server: RackServerView
    let snap: RackSnapshotView
    let finish: RackPalette.Finish
    let model: AppModel
    @Bindable var rack: PatchBayModel

    var body: some View {
        let patchedCables = snap.cables.filter { $0.kind == .serverPatched && $0.targetId == server.name }
        let leadColor = patchedCables.first.map { RackPalette.leadColor(at: Int($0.colorIndex)) } ?? StatusPalette.running

        HStack(spacing: 10) {
            JackPortView(
                jackId: "server:\(server.name)",
                patched: !patchedCables.isEmpty,
                leadColor: leadColor,
                finish: finish
            )
            .onTapGesture {
                if let activeClient = snap.clients.first(where: \.connected) ?? snap.clients.first {
                    Task { await rack.toggleServerCable(clientSlug: activeClient.slug, serverName: server.name, app: model) }
                }
            }

            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 7) {
                    KeycapBadge(label: server.keycap, finish: finish)
                    Text(verbatim: server.name)
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(finish.printPrimary)
                        .lineLimit(1)
                    ServerStatusGlyph(state: server.state, size: 6)
                }
                Text(verbatim: server.summary)
                    .font(.system(size: 10.5))
                    .foregroundStyle(finish.printSecondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }

            Spacer(minLength: 4)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .background(faceplateBackground(finish: finish))
        .onHover { inside in
            rack.hovered = inside ? .server(server.name) : (rack.hovered == .server(server.name) ? nil : rack.hovered)
        }
        .focusable()
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(server.name) MCP server")
        .accessibilityActions {
            ForEach(snap.clients, id: \.slug) { client in
                let isPatched = client.connectedServers.contains(server.name)
                Button(isPatched ? "Unplug \(client.name)" : "Patch \(client.name)") {
                    Task { await rack.toggleServerCable(clientSlug: client.slug, serverName: server.name, app: model) }
                }
            }
        }
    }
}

private struct SkillModuleFaceplate: View {
    let skill: RackSkillView
    let snap: RackSnapshotView
    let finish: RackPalette.Finish
    let model: AppModel
    @Bindable var rack: PatchBayModel

    var body: some View {
        let patchedCables = snap.cables.filter {
            ($0.kind == .skillPatched || $0.kind == .skillHardWired) && $0.targetId == skill.folder
        }
        let leadColor = patchedCables.first.map {
            $0.kind == .skillHardWired ? RackPalette.hardWiredLead : RackPalette.leadColor(at: Int($0.colorIndex))
        } ?? RackPalette.hardWiredLead

        HStack(spacing: 10) {
            JackPortView(
                jackId: "skill:\(skill.folder)",
                patched: !patchedCables.isEmpty,
                leadColor: leadColor,
                finish: finish
            )
            .onTapGesture {
                if let editableClient = snap.clients.first(where: { !skill.hardWiredClients.contains($0.slug) }) {
                    Task { await rack.toggleSkillCable(clientSlug: editableClient.slug, skillFolder: skill.folder, app: model) }
                }
            }

            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 7) {
                    KeycapBadge(label: skill.keycap, finish: finish)
                    Text(verbatim: skill.name)
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(finish.printPrimary)
                        .lineLimit(1)
                    if skill.hasUnapprovedFindings {
                        Image(systemName: "shield.fill")
                            .font(.system(size: 10))
                            .foregroundStyle(StatusPalette.attention)
                    }
                }
                Text(
                    skill.linkedClients.isEmpty && skill.hardWiredClients.isEmpty
                        ? "In shared store"
                        : "\(skill.linkedClients.count + skill.hardWiredClients.count) connected"
                )
                .font(.system(size: 10.5))
                .foregroundStyle(finish.printSecondary)
            }

            Spacer(minLength: 4)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .background(faceplateBackground(finish: finish))
        .onHover { inside in
            rack.hovered = inside ? .skill(skill.folder) : (rack.hovered == .skill(skill.folder) ? nil : rack.hovered)
        }
        .focusable()
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(skill.name) skill")
    }
}

private struct KeycapBadge: View {
    let label: String
    let finish: RackPalette.Finish

    var body: some View {
        Text(verbatim: label)
            .font(.system(size: 10, weight: .semibold, design: .monospaced))
            .foregroundStyle(finish.printSecondary)
            .padding(.horizontal, 5)
            .padding(.vertical, 2)
            .background(finish.keycapFill, in: RoundedRectangle(cornerRadius: 4))
            .overlay(RoundedRectangle(cornerRadius: 4).stroke(finish.keycapStroke, lineWidth: 0.75))
    }
}

private struct JackPortView: View {
    let jackId: String
    let patched: Bool
    let leadColor: Color
    let finish: RackPalette.Finish
    var badge: String? = nil

    var body: some View {
        HStack(spacing: 4) {
            if let badge {
                Text(verbatim: badge)
                    .font(.system(size: 8.5, weight: .semibold, design: .monospaced))
                    .foregroundStyle(finish.printSecondary)
                    .frame(minWidth: 12, alignment: .trailing)
            }
            ZStack {
                Circle()
                    .fill(finish.jackHousing)
                    .frame(width: 20, height: 20)
                    .overlay(Circle().stroke(finish.panelBorder, lineWidth: 1))
                Circle()
                    .fill(finish.jackBore)
                    .frame(width: 11, height: 11)
                if patched {
                    Circle()
                        .fill(leadColor)
                        .frame(width: 7, height: 7)
                }
            }
            .frame(width: 28, height: 28)
            .contentShape(Rectangle())
            .background(
                GeometryReader { geo in
                    let rect = geo.frame(in: .named("patchbay-rack"))
                    Color.clear.preference(
                        key: JackCentersKey.self,
                        value: [jackId: CGPoint(x: rect.midX, y: rect.midY)]
                    )
                }
            )
        }
    }
}

private func faceplateBackground(finish: RackPalette.Finish) -> some View {
    RoundedRectangle(cornerRadius: 6)
        .fill(LinearGradient(colors: [finish.panelTop, finish.panelBottom], startPoint: .top, endPoint: .bottom))
        .overlay(
            RoundedRectangle(cornerRadius: 6)
                .stroke(finish.panelBorder, lineWidth: 1)
        )
        .overlay(alignment: .top) {
            Rectangle()
                .fill(finish.specularEdge)
                .frame(height: 1)
                .padding(.horizontal, 4)
        }
        .shadow(color: .black.opacity(0.24), radius: 3, y: 2)
}

private struct RackCablesOverlay: View {
    @Bindable var rack: PatchBayModel
    let snap: RackSnapshotView
    let model: AppModel
    let reduceMotion: Bool

    var body: some View {
        TimelineView(.animation(paused: rack.allStill || reduceMotion || Driver.isDriving)) { context in
            let _ = rack.stepMotion(date: context.date, reduceMotion: reduceMotion)

            Canvas { gc, _ in
                for cable in snap.cables {
                    guard let from = rack.sourceJackCenter(for: cable),
                          let to = rack.targetJackCenter(for: cable)
                    else { continue }

                    let points: [StrandPoint] = if let sim = rack.simulations[cable.id] {
                        sim.points()
                    } else {
                        settledStrandPoints(fromX: Float(from.x), fromY: Float(from.y), toX: Float(to.x), toY: Float(to.y))
                    }
                    guard points.count >= 2 else { continue }

                    var path = Path()
                    path.move(to: CGPoint(x: CGFloat(points[0].x), y: CGFloat(points[0].y)))
                    for idx in 1..<points.count {
                        let prev = points[idx - 1]
                        let curr = points[idx]
                        let mid = CGPoint(
                            x: CGFloat((prev.x + curr.x) * 0.5),
                            y: CGFloat((prev.y + curr.y) * 0.5)
                        )
                        path.addQuadCurve(to: mid, control: CGPoint(x: CGFloat(prev.x), y: CGFloat(prev.y)))
                    }
                    if let last = points.last {
                        path.addLine(to: CGPoint(x: CGFloat(last.x), y: CGFloat(last.y)))
                    }

                    let isClientPowered = cable.kind != .serverPatched
                        || snap.clients.first(where: { $0.slug == cable.clientSlug })?.connected == true
                    let isHighlighted = isCableHighlighted(cable)
                    let baseOpacity = isClientPowered ? 0.94 : 0.36
                    let opacity: Double = (rack.hovered == nil || isHighlighted) ? baseOpacity : 0.20
                    let color = cable.kind == .skillHardWired
                        ? RackPalette.hardWiredLead
                        : RackPalette.leadColor(at: Int(cable.colorIndex))

                    gc.stroke(
                        path,
                        with: .color(Color.black.opacity(0.32 * opacity)),
                        style: StrokeStyle(lineWidth: 6.5, lineCap: .round, lineJoin: .round)
                    )
                    gc.stroke(
                        path,
                        with: .color(color.opacity(opacity)),
                        style: StrokeStyle(
                            lineWidth: cable.kind == .skillHardWired ? 2.5 : 3.75,
                            lineCap: .round,
                            lineJoin: .round,
                            dash: cable.kind == .skillHardWired ? [6, 4] : []
                        )
                    )
                }

                if let draggingClient = rack.draggingFromClient,
                   let from = (rack.draggingFromJackId.flatMap { rack.jackCenters[$0] })
                        ?? rack.jackCenters["client:\(draggingClient):skill"]
                        ?? rack.jackCenters["client:\(draggingClient)"],
                   let to = rack.dragLocation
                {
                    let pts = settledStrandPoints(
                        fromX: Float(from.x),
                        fromY: Float(from.y),
                        toX: Float(to.x),
                        toY: Float(to.y)
                    )
                    if pts.count >= 2 {
                        var preview = Path()
                        preview.move(to: CGPoint(x: CGFloat(pts[0].x), y: CGFloat(pts[0].y)))
                        for p in pts.dropFirst() {
                            preview.addLine(to: CGPoint(x: CGFloat(p.x), y: CGFloat(p.y)))
                        }
                        gc.stroke(
                            preview,
                            with: .color(Color.white.opacity(0.75)),
                            style: StrokeStyle(lineWidth: 3, lineCap: .round, dash: [5, 4])
                        )
                    }
                }
            }
            .animation(.easeOut(duration: 0.14), value: rack.hovered)
            .allowsHitTesting(false)
        }
    }

    private func isCableHighlighted(_ cable: RackCableView) -> Bool {
        switch rack.hovered {
        case .none: true
        case .client(let slug): cable.clientSlug == slug
        case .server(let name): cable.kind == .serverPatched && cable.targetId == name
        case .skill(let folder): (cable.kind == .skillPatched || cable.kind == .skillHardWired) && cable.targetId == folder
        case .cable(let id): cable.id == id
        }
    }
}

private struct RackHoverHudTag: View {
    let cable: RackCableView
    let clients: [RackClientView]

    var body: some View {
        let clientName = clients.first { $0.slug == cable.clientSlug }?.name ?? cable.clientSlug
        let action = cable.kind == .skillHardWired ? "Reads ~/.agents/skills directly" : "Click jack to unplug"
        Text(verbatim: "\(clientName) ↔ \(cable.targetName) · \(action)")
            .font(.system(size: 11.5, weight: .medium))
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .background(.regularMaterial, in: .capsule)
            .overlay(Capsule().stroke(.separator, lineWidth: 0.5))
    }
}

private struct JackCentersKey: PreferenceKey {
    static let defaultValue: [String: CGPoint] = [:]
    static func reduce(value: inout [String: CGPoint], nextValue: () -> [String: CGPoint]) {
        value.merge(nextValue()) { _, new in new }
    }
}

private extension String {
    func stripPrefix(_ prefix: String) -> String? {
        hasPrefix(prefix) ? String(dropFirst(prefix.count)) : nil
    }
}
