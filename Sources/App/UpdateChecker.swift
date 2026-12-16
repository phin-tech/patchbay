// Sparkle in-place update controller, active only in signed Release builds outside scripted drives.

import AppKit
import Sparkle

@MainActor
final class UpdateChecker {
    static let shared = UpdateChecker()

    private let channels = Channels()
    private lazy var controller = SPUStandardUpdaterController(
        startingUpdater: false, updaterDelegate: channels, userDriverDelegate: nil
    )

    nonisolated static let betaKey = "betaUpdates"
    nonisolated static let runningBeta =
        (Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String)?
            .contains("-beta") ?? false

    var automaticChecks: Bool {
        get { controller.updater.automaticallyChecksForUpdates }
        set { controller.updater.automaticallyChecksForUpdates = newValue }
    }

    func setBetaChannel(_ enabled: Bool) {
        if !Driver.isDriving {
            UserDefaults.standard.set(enabled, forKey: Self.betaKey)
        }
    }

    func start() {
        #if !DEBUG
        guard !Driver.isDriving else { return }
        controller.startUpdater()
        #endif
    }

    func checkForUpdates() {
        guard !Driver.isDriving else { return }
        #if DEBUG
        let alert = NSAlert()
        alert.messageText = "Updates come with the released app"
        alert.informativeText = "Patchbay updates itself once installed from apps.phin.tech."
        alert.runModal()
        #else
        controller.checkForUpdates(nil)
        #endif
    }
}

private final class Channels: NSObject, SPUUpdaterDelegate {
    func allowedChannels(for updater: SPUUpdater) -> Set<String> {
        let beta = UserDefaults.standard.object(forKey: UpdateChecker.betaKey) as? Bool
            ?? UpdateChecker.runningBeta
        return beta ? ["beta"] : []
    }
}
