// Automated off-screen UI driver (`PATCHBAY_STEPS`), keeping windows off every display, executing assertions, and
// capturing 2x Retina PNG screenshots without stealing focus.

import AppKit
import SwiftUI

struct Driver: NSViewRepresentable {
    static var steps: String? { ProcessInfo.processInfo.environment["PATCHBAY_STEPS"] }
    static var isDriving: Bool { steps != nil }
    static var inForeground: Bool { ProcessInfo.processInfo.environment["PATCHBAY_FOREGROUND"] == "1" }
    let model: AppModel

    func makeNSView(context: Context) -> NSView {
        let probe = Probe(model: model)
        probe.openSettings = context.environment.openSettings
        return probe
    }

    func updateNSView(_ view: NSView, context: Context) {}

    final class Probe: NSView {
        let model: AppModel
        private var started = false
        private var failures = 0
        var openSettings: OpenSettingsAction?

        init(model: AppModel) {
            self.model = model
            super.init(frame: .zero)
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError("not made from a nib") }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let window, let steps = Driver.steps, !started else { return }
            started = true
            if !Driver.inForeground {
                Driver.keepOffScreen(window)
                DriverWindows.install()
                window.makeKey()
            }
            let parsed = steps.split(separator: ";").map {
                $0.trimmingCharacters(in: .whitespacesAndNewlines)
                    .split(separator: " ", maxSplits: 1)
                    .map(String.init)
            }.filter { !$0.isEmpty }

            Task {
                while !model.loaded && model.error == nil {
                    try? await Task.sleep(for: .milliseconds(40))
                }
                for step in parsed {
                    say("> \(step.joined(separator: " "))")
                    if await !run(step[0], step.count > 1 ? step[1] : "", in: window) {
                        break
                    }
                }
                exit(failures == 0 ? 0 : 1)
            }
        }

        private func run(_ word: String, _ rest: String, in window: NSWindow) async -> Bool {
            switch word {
            case "wait":
                try? await Task.sleep(for: .seconds(Double(rest) ?? 0.4))
            case "toast-clear":
                model.activeToast = nil
                try? await Task.sleep(for: .milliseconds(80))
            case "place":
                guard let place = Place(rawValue: rest) else { return fail("no place \(rest)") }
                model.place = place
                try? await Task.sleep(for: .milliseconds(250))
            case "expect-place":
                check(model.place.rawValue == rest, "place is \(model.place.rawValue), expected \(rest)")
            case "expect-gateway":
                let state = (model.overview?.listening == true) ? "listening" : "stopped"
                check(state == rest, "gateway is \(state), expected \(rest)")
            case "expect-ui-offscreen":
                DriverWindows.sweep()
                let onScreen = NSApp.windows.filter { win in
                    win.isVisible
                        && win.level < .statusBar
                        && !String(describing: Swift.type(of: win)).contains("StatusBar")
                        && NSScreen.screens.contains { $0.frame.intersects(win.frame) }
                        && win.alphaValue > 0
                }
                check(onScreen.isEmpty, "\(onScreen.count) visible non-transparent windows on screen")
            case "filter":
                model.filterText = rest == "clear" ? "" : rest
                try? await Task.sleep(for: .milliseconds(200))
            case "key":
                type(rest, in: Driver.inForeground ? NSApp.keyWindow ?? window : window)
                try? await Task.sleep(for: .milliseconds(250))
            case "shortcuts":
                var seen: [String: String] = [:]
                func walk(_ menu: NSMenu, _ path: String) {
                    for item in menu.items {
                        if item.isHidden || item.isSeparatorItem { continue }
                        let name = path.isEmpty ? item.title : "\(path) › \(item.title)"
                        if let submenu = item.submenu { walk(submenu, name); continue }
                        guard !item.keyEquivalent.isEmpty else { continue }
                        let mask = item.keyEquivalentModifierMask
                        let fnPrefix = mask.contains(.function) ? "fn+" : ""
                        let key = fnPrefix + CommandKey.describe(item)
                        say("  \(key)  \(name)\(item.isEnabled ? "" : " (dimmed)")")
                        if let other = seen[key] { check(false, "\(key) is both \(other) and \(name)") }
                        seen[key] = name
                    }
                }
                CommandMenus.refresh()
                if let menu = NSApp.mainMenu { walk(menu, "") }
            case "shot":
                window.contentView?.layoutSubtreeIfNeeded()
                window.display()
                try? await Task.sleep(for: .milliseconds(350))
                save(window, to: rest)
            case "sheet-shot":
                guard let sheet = window.attachedSheet ?? settingsWindow?.attachedSheet else {
                    return fail("no attached sheet to capture")
                }
                sheet.contentView?.layoutSubtreeIfNeeded()
                sheet.display()
                try? await Task.sleep(for: .milliseconds(350))
                save(sheet, to: rest)
            case "expect-sheet":
                let shown = (window.attachedSheet ?? settingsWindow?.attachedSheet) != nil ? "shown" : "none"
                check(shown == rest, "sheet is \(shown), expected \(rest)")
            case "close-sheet":
                model.closeAllSheets()
                if let sheet = window.attachedSheet {
                    window.endSheet(sheet)
                }
                try? await Task.sleep(for: .milliseconds(350))
            case "settings":
                let front = NSWorkspace.shared.frontmostApplication?.processIdentifier
                if settingsWindow == nil { openSettings?() }
                for _ in 0..<40 where settingsWindow == nil {
                    try? await Task.sleep(for: .milliseconds(50))
                }
                try? await Task.sleep(for: .milliseconds(350))
                guard let shown = settingsWindow else { return fail("no Settings window") }
                DriverWindows.hide(shown)
                check(
                    NSWorkspace.shared.frontmostApplication?.processIdentifier == front,
                    "frontmost app preserved when opening Settings"
                )
            case "settings-shot":
                guard let shown = settingsWindow else { return fail("no Settings window") }
                shown.contentView?.layoutSubtreeIfNeeded()
                shown.display()
                try? await Task.sleep(for: .milliseconds(350))
                save(shown, to: rest)
            case let word where DriverCommandSteps.words.contains(word):
                return await commandStep(word, rest)
            case let word where DriverSliceHooks.canHandle(word):
                return await DriverSliceHooks.run(word, rest, probe: self, window: window)
            case "quit":
                return false
            default:
                return fail("no step \(word)")
            }
            return true
        }

        var settingsWindow: NSWindow? {
            NSApp.windows.first {
                ($0.identifier?.rawValue.contains("Settings") == true || $0.title.contains("Settings"))
                    && $0 != window
            }
        }

        func type(_ keys: String, in window: NSWindow) {
            var key = Substring(keys)
            var flags: NSEvent.ModifierFlags = []
            let prefixes: [(String, NSEvent.ModifierFlags)] = [
                ("ctrl-", .control), ("opt-", .option), ("shift-", .shift), ("cmd-", .command),
            ]
            while let (prefix, flag) = prefixes.first(where: { key.hasPrefix($0.0) && key.count > $0.0.count }) {
                flags.insert(flag)
                key = key.dropFirst(prefix.count)
            }
            func fnScalar(_ scalar: Int) -> String { String(Character(UnicodeScalar(scalar)!)) }
            let named: [String: (String, UInt16)] = [
                "return": ("\r", 36), "escape": ("\u{1b}", 53), "tab": ("\t", 48), "delete": ("\u{7f}", 51),
                "space": (" ", 49),
                "down": (fnScalar(NSDownArrowFunctionKey), 125), "up": (fnScalar(NSUpArrowFunctionKey), 126),
                "left": (fnScalar(NSLeftArrowFunctionKey), 123), "right": (fnScalar(NSRightArrowFunctionKey), 124),
            ]
            let strokes = named[String(key)].map { [$0] } ?? key.map { (String($0), UInt16(0)) }
            if ["up", "down", "left", "right"].contains(String(key)) {
                flags.formUnion([.numericPad, .function])
            }
            let equivalent = !flags.isDisjoint(with: [.command, .control])
            for (characters, code) in strokes {
                for type in [NSEvent.EventType.keyDown, .keyUp] {
                    guard let event = NSEvent.keyEvent(
                        with: type, location: .zero, modifierFlags: flags, timestamp: 0,
                        windowNumber: window.windowNumber, context: nil, characters: characters,
                        charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code
                    ) else { continue }
                    if Driver.inForeground {
                        NSApp.sendEvent(event)
                    } else if !equivalent {
                        window.sendEvent(event)
                    } else if type == .keyDown {
                        CommandMenus.refresh()
                        let menu = NSApp.mainMenu?.performKeyEquivalent(with: event) == true
                        let taken = menu || window.performKeyEquivalent(with: event)
                        say(taken ? "\(keys) taken by \(menu ? "menus" : "window")" : "no one took \(keys)")
                    }
                }
            }
        }

        func check(_ passed: Bool, _ what: String) {
            if !passed { failures += 1 }
            say("\(passed ? "ok" : "FAILED"): \(what)")
        }

        func fail(_ why: String) -> Bool {
            check(false, why)
            return false
        }

        func say(_ line: String) {
            FileHandle.standardError.write(Data("\(line)\n".utf8))
        }

        func save(_ targetWindow: NSWindow, to path: String) {
            guard let view = targetWindow.contentView?.superview,
                  let image = view.bitmapImageRepForCachingDisplay(in: view.bounds)
            else {
                check(false, "couldn't bitmap window for \(path)")
                return
            }
            view.cacheDisplay(in: view.bounds, to: image)
            do {
                let url = URL(filePath: path)
                try FileManager.default.createDirectory(
                    at: url.deletingLastPathComponent(),
                    withIntermediateDirectories: true
                )
                try image.representation(using: .png, properties: [:])?.write(to: url)
            } catch {
                check(false, "couldn't save \(path): \(error)")
            }
        }
    }
}

/// Extensible step registry so Slices 1–3 register their own `Driver<Area>.swift` handlers without merge churn.
@MainActor
enum DriverSliceHooks {
    typealias Handler = @MainActor (String, String, Driver.Probe, NSWindow) async -> Bool?
    static var handlers: [Handler] = [
        DriverServers.handle,
        DriverClientsLibrary.handle,
        DriverRackAndShell.handle,
    ]

    static func canHandle(_ word: String) -> Bool {
        word.hasPrefix("server-") || word.hasPrefix("expect-server")
            || word.hasPrefix("expect-tool") || word.hasPrefix("expect-pending")
            || word.hasPrefix("team-") || word.hasPrefix("expect-team")
            || word.hasPrefix("client-") || word.hasPrefix("expect-client")
            || word.hasPrefix("lib-") || word.hasPrefix("expect-lib")
            || word.hasPrefix("herdr-") || word.hasPrefix("expect-herdr")
            || word.hasPrefix("rack-") || word.hasPrefix("expect-rack")
            || word.hasPrefix("ui-") || word.hasPrefix("expect-ui-")
    }

    static func run(_ word: String, _ rest: String, probe: Driver.Probe, window: NSWindow) async -> Bool {
        for handler in handlers {
            if let result = await handler(word, rest, probe, window) {
                return result
            }
        }
        return probe.fail("unhandled slice step \(word)")
    }
}
