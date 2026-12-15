// Entry point and Scene definitions for Patchbay.
// Dispatches `patchbay` CLI arguments (`bridge`, `status`, `skills`, `teams`, `--version`, …) synchronously before
// initializing `NSApplication`, so `Contents/MacOS/Patchbay` serves both the signed app and the CLI without flashing
// a window or splitting Keychain ACLs.

import AppKit
import Darwin
import SwiftUI

@main
enum PatchbayEntry {
    static var launchedInBackground: Bool {
        CommandLine.arguments.contains("--background")
    }

    static func main() {
        let args = Array(CommandLine.arguments.dropFirst())
        if let code = tryRunCli(args: args) {
            Darwin.exit(code)
        }
        PatchbayApp.main()
    }
}

struct PatchbayApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    @State private var model = AppModel()

    var body: some Scene {
        Window("Patchbay", id: "main") {
            RootView(model: model)
                .frame(minWidth: 760, minHeight: 520)
                .background(Driver(model: model))
                .commandWindow(model)
        }
        .defaultSize(width: 1120, height: 720)
        .windowToolbarStyle(.unified)
        .defaultLaunchBehavior(PatchbayEntry.launchedInBackground ? .suppressed : .presented)
        .restorationBehavior(Driver.isDriving || PatchbayEntry.launchedInBackground ? .disabled : .automatic)
        .commands { AppCommandMenus(model: model) }

        Settings {
            SettingsContainerView(model: model)
        }

        Window("Welcome to Patchbay", id: "welcome") {
            WelcomeContainerView(model: model)
        }
        .windowResizability(.contentSize)
        .commandsRemoved()
        .defaultLaunchBehavior(.suppressed)
        .restorationBehavior(.disabled)

        MenuBarExtra(isInserted: .constant(!Driver.isDriving)) {
            MenuBarContainerMenu(model: model)
        } label: {
            MenuBarContainerLabel(model: model)
        }
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    private var windowObservers: [NSObjectProtocol] = []

    func applicationWillFinishLaunching(_ notification: Notification) {
        AppLinks.install()
        if Driver.isDriving {
            // Never take a Dock icon or steal focus during automated drives.
            NSApp.setActivationPolicy(.accessory)
            MainActor.assumeIsolated { DriverWindows.install() }
            if let appearance = ProcessInfo.processInfo.environment["PATCHBAY_APPEARANCE"] {
                NSApp.appearance = NSAppearance(named: appearance == "dark" ? .darkAqua : .aqua)
            }
        } else if PatchbayEntry.launchedInBackground {
            NSApp.setActivationPolicy(.accessory)
        }
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        installCrashReports(folder: AppLog.folder.path(percentEncoded: false))
        CommandMenus.refreshBeforeKeys()
        UpdateChecker.shared.start()
        if Driver.isDriving {
            Task { @MainActor in
                try? await Task.sleep(for: .milliseconds(150))
                if NSApp.windows.filter({ $0.title == "Patchbay" || $0.identifier?.rawValue == "main" }).isEmpty {
                    CommandActions.openMainWindow?()
                }
            }
            return
        }

        windowObservers = [
            NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: nil, queue: .main) { _ in
                Task { @MainActor in
                    try? await Task.sleep(for: .milliseconds(50))
                    AppLinks.model?.syncDockPolicy()
                }
            },
            NotificationCenter.default.addObserver(forName: NSWindow.didBecomeKeyNotification, object: nil, queue: .main) { _ in
                Task { @MainActor in AppLinks.model?.syncDockPolicy() }
            },
        ]

        if let model = AppLinks.model {
            if PatchbayEntry.launchedInBackground {
                Task { @MainActor in await model.initialLoad() }
            }
            if let text = model.settings?.hotkey, let hotkey = readHotkey(text: text) {
                GlobalHotkey.shared.onPress = {
                    NSApp.setActivationPolicy(.regular)
                    CommandActions.openMainWindow?()
                    NSApp.activate()
                }
                _ = GlobalHotkey.shared.register(hotkey)
            }
        }
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        guard !Driver.isDriving else { return true }
        if !flag {
            NSApp.setActivationPolicy(.regular)
            CommandActions.openMainWindow?()
            NSApp.activate()
        }
        return true
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        AppLinks.open(urls)
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }
}
