// Menu bar and context menu rendering built directly from `AppCommands.all`.

import SwiftUI

struct AppCommandMenus: Commands {
    let model: AppModel

    var body: some Commands {
        SidebarCommands()
        CommandGroup(after: .appSettings) { CommandMenuContent(spot: .app, model: model) }
        CommandGroup(replacing: .newItem) { CommandMenuContent(spot: .file, model: model) }
        CommandGroup(replacing: .undoRedo) {
            let section0 = AppCommands.edit.filter { $0.place.section == 0 }
            ForEach(section0) { CommandItem(command: $0, context: CommandContext(model: model)) }
        }
        CommandGroup(after: .textEditing) {
            let section1 = AppCommands.edit.filter { $0.place.section > 0 }
            ForEach(section1) { CommandItem(command: $0, context: CommandContext(model: model)) }
        }
        CommandGroup(after: .toolbar) { CommandMenuContent(spot: .viewTop, model: model) }
        CommandGroup(after: .sidebar) {
            CommandMenuContent(spot: .view, model: model)
            Divider()
        }
        CommandMenu("Servers") { CommandMenuContent(spot: .servers, model: model) }
        CommandMenu("Clients") { CommandMenuContent(spot: .clients, model: model) }
        CommandMenu("Library") { CommandMenuContent(spot: .library, model: model) }
        CommandMenu("Herdr") { CommandMenuContent(spot: .herdr, model: model) }
        CommandGroup(replacing: .help) { CommandMenuContent(spot: .help, model: model) }
    }
}

struct CommandMenuContent: View {
    let spot: MenuSpot
    let context: CommandContext
    var rowMenu = false

    init(spot: MenuSpot, model: AppModel) {
        self.spot = spot
        self.context = CommandContext(model: model)
    }

    init(spot: MenuSpot, context: CommandContext, rowMenu: Bool) {
        self.spot = spot
        self.context = context
        self.rowMenu = rowMenu
    }

    var body: some View {
        let _ = CommandMenus.clock.tick
        let sections = MenuLayout.sections(spot, rowMenu: rowMenu)
        let headings = AppCommands.headings[spot] ?? [:]
        ForEach(Array(sections.enumerated()), id: \.offset) { index, section in
            if index > 0 && (headings[section.number] == nil || headings[sections[index - 1].number] == nil) {
                Divider()
            }
            if let heading = headings[section.number] {
                Section(heading) { entries(section.entries) }
            } else {
                entries(section.entries)
            }
        }
    }

    @ViewBuilder private func entries(_ entries: [MenuLayout.Entry]) -> some View {
        ForEach(entries) { entry in
            switch entry {
            case .command(let command):
                CommandItem(command: command, context: context, symbol: rowMenu)
            case .submenu(let name, let subsections):
                let all = subsections.flatMap(\.self)
                Group {
                    if rowMenu, let symbol = AppCommands.submenuSymbols[name] {
                        Menu(name, systemImage: symbol) { submenu(subsections) }
                    } else {
                        Menu(name) { submenu(subsections) }
                    }
                }
                .disabled(!all.contains { $0.available(in: context) })
            }
        }
    }

    @ViewBuilder private func submenu(_ subsections: [[AppCommand]]) -> some View {
        ForEach(Array(subsections.enumerated()), id: \.offset) { index, commands in
            if index > 0 { Divider() }
            ForEach(commands) { CommandItem(command: $0, context: context, symbol: rowMenu) }
        }
    }
}

struct CommandItem: View {
    let command: AppCommand
    let context: CommandContext
    var symbol = false

    var body: some View {
        if command.isShown(context) {
            let title = Bundle.main.localizedString(forKey: command.title(in: context), value: nil, table: nil)
            Group {
                if let isOn = command.isOn {
                    Toggle(title, isOn: Binding(get: { isOn(context) }, set: { _ in command.perform(in: context) }))
                } else if symbol, let image = command.symbol {
                    Button(title, systemImage: image) { command.perform(in: context) }
                } else {
                    Button(title) { command.perform(in: context) }
                }
            }
            .keyboardShortcut(command.key.map { KeyboardShortcut($0.equivalent, modifiers: $0.modifiers) })
            .disabled(!command.isEnabled(context))
        }
    }
}

struct CommandButton: View {
    let id: String
    let model: AppModel
    var title: String?
    var symbol: String?

    var body: some View {
        if let command = AppCommands.command(id) {
            let context = CommandContext(model: model)
            Button(title ?? command.title(in: context), systemImage: symbol ?? command.symbol ?? "circle") {
                command.perform(in: context)
            }
            .help(title ?? command.title(in: context))
            .disabled(!command.available(in: context))
        }
    }
}

enum MenuLayout {
    enum Entry: Identifiable {
        case command(AppCommand)
        case submenu(String, [[AppCommand]])

        var id: String {
            switch self {
            case .command(let command): command.id
            case .submenu(let name, _): "submenu \(name)"
            }
        }
    }

    struct Section {
        let number: Int
        var entries: [Entry]
    }

    @MainActor
    static func sections(_ spot: MenuSpot, rowMenu: Bool = false) -> [Section] {
        let commands = AppCommands.all.filter { $0.place.spot == spot && (!rowMenu || $0.inRowMenu) }
        var sections: [Section] = []
        for command in commands {
            let number = command.place.section
            if sections.last?.number != number { sections.append(Section(number: number, entries: [])) }
            guard let name = command.place.submenu else {
                sections[sections.count - 1].entries.append(.command(command))
                continue
            }
            if sections[sections.count - 1].entries.contains(where: { $0.id == "submenu \(name)" }) { continue }
            let inside = commands.filter { $0.place.submenu == name && $0.place.section == number }
            let subsections = Dictionary(grouping: inside, by: \.place.subsection)
                .sorted { $0.key < $1.key }
                .map(\.value)
            sections[sections.count - 1].entries.append(.submenu(name, subsections))
        }
        return sections
    }
}
