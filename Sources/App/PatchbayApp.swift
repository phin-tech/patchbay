// Entry point and Scene definitions for Patchbay.
// Dispatches `patchbay` CLI arguments (`bridge`, `status`, `skills`, `teams`, `--version`, …) synchronously before
// initializing `NSApplication`, so `Contents/MacOS/Patchbay` serves both the signed app and the CLI without flashing
// a window or splitting Keychain ACLs.

import AppKit
import Darwin
import SwiftUI

@main
enum PatchbayEntry {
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
    func applicationWillFinishLaunching(_ notification: Notification) {
        AppLinks.install()
        guard Driver.isDriving else { return }
        // Never take a Dock icon or steal focus during automated drives.
        NSApp.setActivationPolicy(.accessory)
        MainActor.assumeIsolated { DriverWindows.install() }
        if let appearance = ProcessInfo.processInfo.environment["PATCHBAY_APPEARANCE"] {
            NSApp.appearance = NSAppearance(named: appearance == "dark" ? .darkAqua : .aqua)
        }
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        installCrashReports(folder: AppLog.folder.path(percentEncoded: false))
        CommandMenus.refreshBeforeKeys()
        UpdateChecker.shared.start()
        if !Driver.isDriving, let model = AppLinks.model {
            if let text = model.settings?.hotkey, let hotkey = readHotkey(text: text) {
                GlobalHotkey.shared.onPress = {
                    CommandActions.openMainWindow?()
                    NSApp.activate()
                }
                _ = GlobalHotkey.shared.register(hotkey)
            }
            if model.overview?.connectedClients == 0 {
                CommandActions.openWelcomeWindow?()
            }
        }
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        AppLinks.open(urls)
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }
}
