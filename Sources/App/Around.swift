// Logging, crash report checks, Carbon global shortcut registration, and external `patchbay:` link handling.
// Driven runs isolate logs and crash markers inside `PATCHBAY_HOME` and never claim the user's real global hotkey.

import AppKit
import Carbon.HIToolbox
import os

final class AppLog: LogSink, Sendable {
    static let shared = AppLog()

    static let folder: URL = {
        let env = ProcessInfo.processInfo.environment
        if env["PATCHBAY_STEPS"] != nil, let home = env["PATCHBAY_HOME"] {
            return URL(filePath: home).appending(path: "Logs")
        }
        if let custom = env["PATCHBAY_LOGS"], !custom.isEmpty {
            return URL(filePath: custom)
        }
        return URL.libraryDirectory.appending(path: "Logs/tech.phin.patchbay")
    }()

    static let diagnostics: URL = {
        let env = ProcessInfo.processInfo.environment
        if env["PATCHBAY_STEPS"] != nil, let home = env["PATCHBAY_HOME"] {
            return URL(filePath: home).appending(path: "DiagnosticReports")
        }
        return URL.libraryDirectory.appending(path: "Logs/DiagnosticReports")
    }()

    private static let maxBytes = 5_000_000
    private let logger = Logger(subsystem: "tech.phin.patchbay", category: "app")
    private let queue = DispatchQueue(label: "tech.phin.patchbay.log")
    let file = AppLog.folder.appending(path: "patchbay.log")

    func info(_ message: String) { log(level: .info, message: message) }
    func warning(_ message: String) { log(level: .warning, message: message) }
    func error(_ message: String) { log(level: .error, message: message) }

    func log(level: LogLevel, message: String) {
        switch level {
        case .info: logger.info("\(message, privacy: .public)")
        case .warning: logger.warning("\(message, privacy: .public)")
        case .error: logger.error("\(message, privacy: .public)")
        }
        let line = "\(Date.now.formatted(.iso8601)) \(level) \(message)\n"
        let file = file
        queue.async {
            let fm = FileManager.default
            try? fm.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            if let size = try? fm.attributesOfItem(atPath: file.path)[.size] as? Int, size > Self.maxBytes {
                let older = file.appendingPathExtension("1")
                try? fm.removeItem(at: older)
                try? fm.moveItem(at: file, to: older)
            }
            if let handle = try? FileHandle(forWritingTo: file) {
                handle.seekToEndOfFile()
                handle.write(Data(line.utf8))
                try? handle.close()
            } else {
                try? Data(line.utf8).write(to: file)
            }
        }
    }

    func flush() { queue.sync {} }
}

@MainActor
final class GlobalHotkey {
    static let shared = GlobalHotkey()
    var onPress: () -> Void = {}
    private var registered: EventHotKeyRef?
    private var handler: EventHandlerRef?

    @discardableResult
    func register(_ hotkey: Hotkey) -> OSStatus {
        unregister()
        installHandler()
        var modifiers: UInt32 = 0
        if hotkey.command { modifiers |= UInt32(cmdKey) }
        if hotkey.option { modifiers |= UInt32(optionKey) }
        if hotkey.control { modifiers |= UInt32(controlKey) }
        if hotkey.shift { modifiers |= UInt32(shiftKey) }
        // "PtBy" signature.
        let id = EventHotKeyID(signature: 0x5074_4279, id: 1)
        var made: EventHotKeyRef?
        let status = RegisterEventHotKey(hotkey.keyCode, modifiers, id, GetApplicationEventTarget(), 0, &made)
        if status == noErr { registered = made }
        return status
    }

    func unregister() {
        if let registered { UnregisterEventHotKey(registered) }
        registered = nil
    }

    var isRegistered: Bool { registered != nil }

    private func installHandler() {
        guard handler == nil else { return }
        var pressed = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetApplicationEventTarget(), { _, _, _ in
            MainActor.assumeIsolated { GlobalHotkey.shared.onPress() }
            return noErr
        }, 1, &pressed, nil, &handler)
    }

    static func describeFailure(_ status: OSStatus) -> String {
        status == eventHotKeyExistsErr
            ? "That shortcut is already taken by another running app."
            : "macOS couldn’t register that shortcut (\(status))."
    }
}

@MainActor
enum AppLinks {
    static weak var model: AppModel?
    private static var queued: [URL] = []

    static func install() {
        setLogSink(sink: AppLog.shared)
        installCrashReports(folder: AppLog.folder.path(percentEncoded: false))
    }

    static func wire(_ model: AppModel) {
        self.model = model
        let pending = queued
        queued.removeAll()
        for url in pending {
            handle(url, on: model)
        }
    }

    static func open(_ urls: [URL]) {
        guard let model else {
            queued.append(contentsOf: urls)
            return
        }
        for url in urls {
            handle(url, on: model)
        }
    }

    static func handle(_ url: URL, on model: AppModel) {
        switch readPatchbayLink(url: url.absoluteString) {
        case .window:
            CommandActions.openMainWindow?()
            if !Driver.isDriving { NSApp.activate() }
        case .settings:
            CommandActions.openSettings?()
            if !Driver.isDriving { NSApp.activate() }
        case .place(let name):
            if let place = Place(rawValue: name) {
                model.place = place
            }
            CommandActions.openMainWindow?()
            if !Driver.isDriving { NSApp.activate() }
        case .nothing(let why):
            AppLog.shared.warning("ignored URL \(url.absoluteString): \(why)")
        }
    }
}
