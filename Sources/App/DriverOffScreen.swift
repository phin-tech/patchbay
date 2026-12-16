// Keeps the primary window pinned off-screen across SwiftUI content resizes during hidden drives.

import AppKit

extension Driver {
    @MainActor private static var watching: [NSObjectProtocol] = []

    @MainActor static func keepOffScreen(_ window: NSWindow) {
        window.alphaValue = 0
        window.ignoresMouseEvents = true
        hide(window)
        watching += [NSWindow.didMoveNotification, NSWindow.didResizeNotification].map { name in
            NotificationCenter.default.addObserver(forName: name, object: window, queue: .main) { note in
                guard let window = note.object as? NSWindow else { return }
                MainActor.assumeIsolated { hide(window) }
            }
        }
    }

    @MainActor private static func hide(_ window: NSWindow) {
        if window.frame.origin.x > -1_000 {
            window.setFrameOrigin(NSPoint(x: -20_000, y: -20_000))
        }
    }
}
