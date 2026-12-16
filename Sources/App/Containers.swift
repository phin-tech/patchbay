// Placeholder container views wired in Slice 0 and replaced slice-by-slice in Slices 1–3 so each slice touches only
// its own files.

import SwiftUI

struct PatchBayContainerView: View {
    let model: AppModel

    var body: some View {
        PatchBayView(model: model, rack: model.rack)
    }
}

struct ServersContainerView: View {
    let model: AppModel

    var body: some View {
        ServersWorkspaceView(model: model, servers: model.servers)
    }
}

struct ClientsContainerView: View {
    let model: AppModel

    var body: some View {
        ClientsWorkspaceView(model: model, clients: model.clients)
    }
}

struct LibraryContainerView: View {
    let model: AppModel
    let kind: LibraryPlaceKind

    var body: some View {
        let libraryKind: LibraryKind = switch kind {
        case .skills: .skill
        case .agents: .agent
        case .instructions: .instruction
        }
        LibraryWorkspaceView(model: model, library: model.library, kind: libraryKind)
    }
}

struct HerdrContainerView: View {
    let model: AppModel

    var body: some View {
        HerdrWorkspaceView(model: model, herdr: model.herdr)
    }
}

struct SettingsContainerView: View {
    let model: AppModel

    var body: some View {
        SettingsWindowView(model: model)
    }
}

struct WelcomeContainerView: View {
    let model: AppModel

    var body: some View {
        WelcomeView(model: model)
    }
}

struct MenuBarContainerMenu: View {
    let model: AppModel

    var body: some View {
        MenuBarMenuView(model: model)
    }
}

struct MenuBarContainerLabel: View {
    let model: AppModel

    var body: some View {
        MenuBarStatusLabel(model: model)
    }
}
