// Keeps every window opened during a hidden drive off every display and transparent (`alphaValue = 0`) before Core
// Animation commits, so nothing ever flashes on the maintainer's screen or steals focus. `cacheDisplay` still renders
// full-opacity frames regardless of window alpha.

import AppKit
import SwiftUI

@MainActor
enum DriverWindows {
    private static var observer: CFRunLoopObserver?
    private static var watching: [NSObjectProtocol] = []
    static var drivenMain: NSWindow?
    static var drivenWelcome: NSWindow?

    static func install() {
        guard Driver.isDriving, !Driver.inForeground, observer == nil else { return }
        NSWindow.allowsAutomaticWindowTabbing = false
        let made = CFRunLoopObserverCreateWithHandler(
            nil,
            CFRunLoopActivity.beforeWaiting.rawValue,
            true,
            1_000_000
        ) { _, _ in
            MainActor.assumeIsolated { sweep() }
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), made, .commonModes)
        observer = made
        watching = [
            NSWindow.didUpdateNotification,
            NSWindow.didBecomeKeyNotification,
            NSWindow.didMoveNotification,
            NSWindow.didResizeNotification,
            NSWindow.didChangeOcclusionStateNotification,
        ].map { name in
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: nil) { note in
                guard let window = note.object as? NSWindow else { return }
                MainActor.assumeIsolated { hide(window) }
            }
        }
        sweep()
    }

    static func sweep() {
        for window in NSApp.windows { hide(window) }
    }

    static func hide(_ window: NSWindow) {
        guard !Driver.inForeground,
              window.level < .statusBar,
              !String(describing: type(of: window)).contains("StatusBar")
        else { return }
        guard NSScreen.screens.contains(where: { $0.frame.intersects(window.frame) }) else { return }
        if window.alphaValue == 0 && window.frame.minX < -1_000 { return }
        if window.attachedSheet == nil,
           window.sheetParent == nil,
           !(window is NSPanel) || window.parent == nil
        {
            window.alphaValue = 0
        }
        window.ignoresMouseEvents = true
        window.setFrameOrigin(NSPoint(x: -20_000, y: -20_000 + window.frame.height))
    }

    static func ensureMainWindow(_ model: AppModel) {
        let hasMain = NSApp.windows.contains { win in
            win.title == "Patchbay" || win.identifier?.rawValue.contains("main") == true
        }
        guard !hasMain, drivenMain == nil else { return }
        if let openMain = CommandActions.openMainWindow {
            openMain()
            return
        }
        let window = NSWindow(
            contentRect: NSRect(x: -20_000, y: -20_000, width: 1120, height: 720),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.title = "Patchbay"
        window.identifier = NSUserInterfaceItemIdentifier("main-driven")
        window.alphaValue = 0
        window.isReleasedWhenClosed = false
        window.ignoresMouseEvents = true
        window.contentView = NSHostingView(
            rootView: RootView(model: model)
                .frame(minWidth: 760, minHeight: 520)
                .background(Driver(model: model))
                .commandWindow(model)
        )
        window.setFrameOrigin(NSPoint(x: -20_000, y: -20_000))
        window.makeKey()
        drivenMain = window
    }

    static func welcome(_ model: AppModel) -> NSWindow {
        let window = NSWindow(
            contentRect: NSRect(x: -20_000, y: -20_000, width: 600, height: 480),
            styleMask: [.titled, .closable],
            backing: .buffered,
            defer: false
        )
        window.title = "Welcome to Patchbay"
        window.identifier = NSUserInterfaceItemIdentifier("welcome-driven")
        window.alphaValue = 0
        window.isReleasedWhenClosed = false
        window.ignoresMouseEvents = true
        window.contentView = NSHostingView(rootView: WelcomeContainerView(model: model))
        window.setFrameOrigin(NSPoint(x: -20_000, y: -20_000))
        window.orderBack(nil)
        return window
    }
}
