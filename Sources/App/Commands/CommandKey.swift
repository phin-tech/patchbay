// Keyboard shortcut representation and menu bar synchronization before key equivalents (`CommandMenus`).

import AppKit
import SwiftUI

struct CommandKey: Hashable, Sendable {
    let character: Character
    let modifiers: EventModifiers

    init(_ character: Character, _ modifiers: EventModifiers = .command) {
        self.character = character
        self.modifiers = modifiers
    }

    init(key: KeyEquivalent, _ modifiers: EventModifiers = .command) {
        self.init(key.character, modifiers)
    }

    var equivalent: KeyEquivalent { KeyEquivalent(character) }

    static func == (a: CommandKey, b: CommandKey) -> Bool { a.symbol == b.symbol }
    func hash(into hasher: inout Hasher) { hasher.combine(symbol) }

    var symbol: String {
        Self.symbol(
            control: modifiers.contains(.control),
            option: modifiers.contains(.option),
            shift: modifiers.contains(.shift),
            command: modifiers.contains(.command),
            scalars: String(character).unicodeScalars.map(\.value)
        )
    }

    static func describe(_ item: NSMenuItem) -> String {
        let mask = item.keyEquivalentModifierMask
        return symbol(
            control: mask.contains(.control),
            option: mask.contains(.option),
            shift: mask.contains(.shift),
            command: mask.contains(.command),
            scalars: item.keyEquivalent.unicodeScalars.map(\.value)
        )
    }

    private static func symbol(control: Bool, option: Bool, shift: Bool, command: Bool, scalars: [UInt32]) -> String {
        let key = scalars.map { scalar -> String in
            switch scalar {
            case 0x7F, 0x08: "⌫"
            case 0x0D, 0x03: "↩"
            case 0x1B: "⎋"
            case 0x20: "Space"
            case 0xF700: "↑"
            case 0xF701: "↓"
            case 0xF702: "←"
            case 0xF703: "→"
            default: UnicodeScalar(scalar).map { String($0).uppercased() } ?? "?"
            }
        }.joined()
        return (control ? "⌃" : "") + (option ? "⌥" : "") + (shift ? "⇧" : "") + (command ? "⌘" : "") + key
    }
}

@MainActor
enum CommandMenus {
    static let clock = Clock()

    @MainActor @Observable
    final class Clock {
        var tick = 0
    }

    static func refresh() {
        clock.tick += 1
        func update(_ menu: NSMenu) {
            menu.delegate?.menuNeedsUpdate?(menu)
            menu.update()
            menu.items.compactMap(\.submenu).forEach(update)
        }
        NSApp.mainMenu?.items.compactMap(\.submenu).forEach(update)
    }

    static func refreshBeforeKeys() {
        NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            if !event.modifierFlags.isDisjoint(with: [.command, .control]) {
                MainActor.assumeIsolated { refresh() }
            }
            return event
        }
    }
}
