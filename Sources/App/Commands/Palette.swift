// Command Palette (⌘K) and Keys reference sheet (⌘/), both generated directly from `AppCommands.all`.

import SwiftUI

struct PaletteItem: Identifiable {
    let id: String
    let title: String
    let detail: String
    let key: String?
    let command: AppCommand
}

@MainActor @Observable
final class PaletteModel {
    var shown = false
    var query = "" {
        didSet { selection = 0 }
    }
    var selection = 0

    func open(_ query: String = "") {
        self.query = query
        selection = 0
        shown = true
        CommandActions.window?.makeFirstResponder(nil)
    }

    func close() {
        shown = false
    }

    func items(_ model: AppModel) -> [PaletteItem] {
        let typed = query.trimmingCharacters(in: .whitespaces)
        let context = CommandContext(model: model, fromPalette: true)
        let recent = CommandHistory.shared.recent
        let all = AppCommands.all
        let scored = all.enumerated().compactMap { order, command -> (PaletteItem, Int, Int)? in
            guard command.id != "app.palette", command.available(in: context) else { return nil }
            let title = command.title(in: context)
            let rank = recent.firstIndex(of: command.id) ?? Int.max
            var score = 0
            if !typed.isEmpty {
                if let titled = Fuzzy.score(typed, in: title) {
                    score = titled + 50
                } else if let other = ([command.path] + command.keywords).compactMap({ Fuzzy.score(typed, in: $0) }).max() {
                    score = other
                } else {
                    return nil
                }
            }
            let item = PaletteItem(
                id: command.id,
                title: title,
                detail: command.path,
                key: command.key?.symbol,
                command: command
            )
            return (item, score, rank == .max ? Int.max - (all.count - order) : rank)
        }
        return scored.sorted { a, b in a.1 != b.1 ? a.1 > b.1 : a.2 < b.2 }.map(\.0)
    }

    func move(_ by: Int, in model: AppModel) {
        let count = items(model).count
        guard count > 0 else { return }
        selection = min(max(selection + by, 0), count - 1)
    }

    func run(_ model: AppModel, at index: Int? = nil) {
        let items = items(model)
        let at = index ?? selection
        guard items.indices.contains(at) else { return }
        close()
        items[at].command.perform(in: CommandContext(model: model, fromPalette: true))
    }
}

enum Fuzzy {
    static func score(_ query: String, in text: String) -> Int? {
        let typed = query.lowercased().filter { !$0.isWhitespace }
        let words = Array(text.lowercased())
        guard !typed.isEmpty else { return 0 }
        func startsWord(_ at: Int) -> Bool {
            at == 0 || words[at - 1] == " " || words[at - 1] == "-" || words[at - 1] == "/"
        }
        let compact = String(words).filter { !$0.isWhitespace }
        if let range = String(words).range(of: typed) {
            let at = String(words).distance(from: String(words).startIndex, to: range.lowerBound)
            return (startsWord(at) ? 1000 : 700) - at
        }
        if compact.contains(typed) { return 600 }
        var score = 0
        var at = 0
        var previous = -1
        var first = -1
        for letter in typed {
            guard at < words.count, let found = words[at...].firstIndex(of: letter) else { return nil }
            if first < 0 { first = found }
            score += 10
            if found == previous + 1 { score += 15 }
            if startsWord(found) { score += 20 }
            previous = found
            at = found + 1
        }
        let skipped = previous - first + 1 - typed.count
        return max(score - skipped * 3, 1)
    }
}

extension View {
    func commandWindow(_ model: AppModel) -> some View {
        modifier(CommandWindowModifier(model: model))
    }
}

private struct CommandWindowModifier: ViewModifier {
    @Bindable var model: AppModel
    @Environment(\.openSettings) private var openSettings
    @Environment(\.openWindow) private var openWindow

    func body(content: Content) -> some View {
        content
            .overlay(alignment: .top) {
                if model.palette.shown {
                    PaletteView(model: model, palette: model.palette)
                }
            }
            .sheet(isPresented: $model.showingKeysSheet) {
                KeysSheetView(model: model)
            }
            .onAppear {
                CommandActions.openSettings = { openSettings() }
                CommandActions.openMainWindow = { openWindow(id: "main") }
                CommandActions.openWelcomeWindow = { openWindow(id: "welcome") }
            }
            .background(WindowFinder())
    }
}

private struct WindowFinder: NSViewRepresentable {
    func makeNSView(context: Context) -> NSView { Finder() }
    func updateNSView(_ view: NSView, context: Context) {}

    final class Finder: NSView {
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if let window { CommandActions.window = window }
        }
    }
}

struct PaletteView: View {
    let model: AppModel
    @Bindable var palette: PaletteModel
    @FocusState private var focused: Bool

    var body: some View {
        let items = palette.items(model)
        ZStack(alignment: .top) {
            Color.clear
                .contentShape(.rect)
                .onTapGesture { palette.close() }
            VStack(spacing: 0) {
                HStack(spacing: 8) {
                    Image(systemName: "magnifyingglass")
                        .foregroundStyle(.secondary)
                    TextField("Run a command…", text: $palette.query)
                        .textFieldStyle(.plain)
                        .font(.system(size: 15))
                        .focused($focused)
                        .onSubmit { palette.run(model) }
                        .onKeyPress(.downArrow) { palette.move(1, in: model); return .handled }
                        .onKeyPress(.upArrow) { palette.move(-1, in: model); return .handled }
                        .onKeyPress(.escape) { palette.close(); return .handled }
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 12)
                Divider()
                if items.isEmpty {
                    Text("No matching commands.")
                        .font(.system(size: 13))
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 20)
                } else {
                    ScrollViewReader { scroller in
                        ScrollView {
                            VStack(spacing: 2) {
                                ForEach(Array(items.enumerated()), id: \.element.id) { index, item in
                                    PaletteRow(item: item, chosen: index == palette.selection)
                                        .id(index)
                                        .onTapGesture { palette.run(model, at: index) }
                                }
                            }
                            .padding(6)
                        }
                        .frame(height: CGFloat(min(items.count, 9)) * PaletteRow.height + 12)
                        .onChange(of: palette.selection) { _, at in scroller.scrollTo(at) }
                    }
                }
            }
            .frame(width: 540)
            .background(.regularMaterial, in: .rect(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).stroke(.separator))
            .shadow(color: .black.opacity(0.22), radius: 20, y: 8)
            .padding(.top, 48)
        }
        .task {
            for _ in 0..<10 where !focused {
                focused = true
                try? await Task.sleep(for: .milliseconds(50))
            }
        }
    }
}

private struct PaletteRow: View {
    static let height: CGFloat = 28
    let item: PaletteItem
    let chosen: Bool

    var body: some View {
        HStack(spacing: 10) {
            Text(item.title)
                .font(.system(size: 13))
                .lineLimit(1)
                .foregroundStyle(chosen ? Color.white : Color.primary)
            Spacer(minLength: 12)
            Text(item.detail)
                .lineLimit(1)
                .font(.system(size: 12))
                .foregroundStyle(chosen ? Color.white.opacity(0.85) : Color.secondary)
            if let key = item.key {
                Text(key)
                    .font(.system(size: 12, design: .monospaced))
                    .foregroundStyle(chosen ? Color.white.opacity(0.9) : Color.secondary)
                    .frame(minWidth: 48, alignment: .trailing)
            }
        }
        .padding(.horizontal, 10)
        .frame(height: Self.height)
        .background(chosen ? Color.accentColor : .clear, in: .rect(cornerRadius: 5))
        .contentShape(.rect)
    }
}

struct KeysSheetView: View {
    let model: AppModel
    @Environment(\.dismiss) private var dismiss

    private var groupedKeys: [(String, [(String, String)])] {
        let context = CommandContext(model: model)
        var groups: [(String, [(String, String)])] = []
        for command in AppCommands.all {
            guard let key = command.key?.symbol else { continue }
            let menu = command.place.spot.title
            let pair = (command.title(in: context), key)
            if let idx = groups.firstIndex(where: { $0.0 == menu }) {
                groups[idx].1.append(pair)
            } else {
                groups.append((menu, [pair]))
            }
        }
        return groups
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text("Keyboard Shortcuts")
                    .font(.system(size: 17, weight: .semibold))
                Spacer()
                Button("Done") { dismiss() }
                    .keyboardShortcut(.cancelAction)
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 16)
            Divider()
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    ForEach(groupedKeys, id: \.0) { menu, items in
                        VStack(alignment: .leading, spacing: 8) {
                            Text(menu)
                                .font(.system(size: 13, weight: .semibold))
                                .foregroundStyle(.secondary)
                            VStack(spacing: 0) {
                                ForEach(Array(items.enumerated()), id: \.offset) { idx, entry in
                                    if idx > 0 { Divider() }
                                    HStack {
                                        Text(entry.0)
                                            .font(.system(size: 13))
                                        Spacer()
                                        Text(entry.1)
                                            .font(.system(size: 12, design: .monospaced))
                                            .foregroundStyle(.secondary)
                                    }
                                    .padding(.horizontal, 12)
                                    .padding(.vertical, 7)
                                }
                            }
                            .background(Color(nsColor: .quaternarySystemFill), in: .rect(cornerRadius: 8))
                        }
                    }
                }
                .padding(20)
            }
        }
        .frame(width: 460, height: 480)
    }
}
