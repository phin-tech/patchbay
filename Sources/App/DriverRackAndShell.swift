// Automated driver steps for Slice 3: `PatchBayView` cable patching/unplugging, `Welcome` off-screen window,
// and `Take the Tour` overlay verification.

import AppKit

@MainActor
enum DriverRackAndShell {
    static func handle(
        _ word: String,
        _ rest: String,
        probe: Driver.Probe,
        window: NSWindow
    ) async -> Bool? {
        let model = probe.model

        switch word {
        case "rack-toggle-server":
            let parts = rest.split(separator: " ").map(String.init)
            guard parts.count == 2 else { return probe.fail("rack-toggle-server <client> <server>") }
            await model.rack.toggleServerCable(clientSlug: parts[0], serverName: parts[1], app: model)
            try? await Task.sleep(for: .milliseconds(300))

        case "rack-toggle-skill":
            let parts = rest.split(separator: " ").map(String.init)
            guard parts.count == 2 else { return probe.fail("rack-toggle-skill <client> <skill>") }
            await model.rack.toggleSkillCable(clientSlug: parts[0], skillFolder: parts[1], app: model)
            try? await Task.sleep(for: .milliseconds(300))

        case "expect-rack-cable":
            let parts = rest.split(separator: " ").map(String.init)
            guard parts.count == 3 else { return probe.fail("expect-rack-cable <client> <target> <yes|no>") }
            await model.rack.reload(using: model)
            let has = model.rack.snapshot?.cables.contains {
                $0.clientSlug == parts[0] && $0.targetId == parts[1]
            } ?? false
            let actual = has ? "yes" : "no"
            probe.check(actual == parts[2], "cable \(parts[0])<->\(parts[1]) is \(actual), expected \(parts[2])")

        case "ui-welcome-shot":
            guard let welcomeWin = NSApp.windows.first(where: {
                $0.title == "Welcome to Patchbay" && $0 != window
            }) else {
                return probe.fail("no Welcome window open")
            }
            DriverWindows.hide(welcomeWin)
            welcomeWin.contentView?.layoutSubtreeIfNeeded()
            welcomeWin.display()
            try? await Task.sleep(for: .milliseconds(300))
            probe.save(welcomeWin, to: rest)

        default:
            return nil
        }
        return true
    }
}
