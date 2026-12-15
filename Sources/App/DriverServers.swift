// Automated driver steps for Slice 1: `Servers` selection, filtering, saving secrets in memory, tool toggles,
// Add Server sheet (`Catalog` & `Paste`), and Pending team update diff review & acceptance.

import AppKit

@MainActor
enum DriverServers {
    static func handle(
        _ word: String,
        _ rest: String,
        probe: Driver.Probe,
        window: NSWindow
    ) async -> Bool? {
        let model = probe.model
        let servers = model.servers

        switch word {
        case "server-select":
            await servers.reload(using: model)
            guard servers.rows.contains(where: { $0.name == rest }) else {
                return probe.fail("no server \(rest)")
            }
            servers.selectServer(rest)
            try? await Task.sleep(for: .milliseconds(250))

        case "expect-server-state":
            let parts = rest.split(separator: " ").map(String.init)
            guard parts.count == 2,
                  let row = servers.rows.first(where: { $0.name == parts[0] })
            else {
                return probe.fail("expect-server-state <name> <state>")
            }
            let actual = switch row.state {
            case .running: "running"
            case .starting: "starting"
            case .idle: "idle"
            case .needsSecret: "needs-secret"
            case .needsSignIn: "needs-sign-in"
            case .failed: "failed"
            case .offered: "offered"
            case .off: "off"
            }
            probe.check(actual == parts[1], "\(parts[0]) is \(actual), expected \(parts[1])")

        case "expect-server-count":
            let expected = Int(rest) ?? -1
            probe.check(servers.rows.count == expected, "servers count is \(servers.rows.count), expected \(expected)")

        case "server-save-secret":
            let parts = rest.split(separator: " ", maxSplits: 1).map(String.init)
            guard parts.count == 2,
                  let row = servers.rows.first(where: { $0.name == parts[0] }),
                  let secret = row.missingSecrets.first ?? row.allSecrets.first
            else {
                return probe.fail("server-save-secret <name> <secret>")
            }
            await servers.saveSecret(account: secret.account, secret: parts[1], serverName: parts[0], app: model)
            try? await Task.sleep(for: .milliseconds(250))

        case "server-toggle-tool":
            let parts = rest.split(separator: " ").map(String.init)
            guard parts.count == 3 else {
                return probe.fail("server-toggle-tool <server> <tool> <on|off>")
            }
            await servers.setToolExposed(
                serverName: parts[0],
                toolName: parts[1],
                exposed: parts[2] == "on",
                app: model
            )
            try? await Task.sleep(for: .milliseconds(250))

        case "expect-tool-exposed":
            let parts = rest.split(separator: " ").map(String.init)
            guard parts.count == 3,
                  let row = servers.rows.first(where: { $0.name == parts[0] }),
                  let tool = row.tools.first(where: { $0.name == parts[1] })
            else {
                return probe.fail("expect-tool-exposed <server> <tool> <on|off>")
            }
            let actual = tool.exposed ? "on" : "off"
            probe.check(actual == parts[2], "\(parts[0]).\(parts[1]) is \(actual), expected \(parts[2])")

        case "server-add-sheet":
            let tab: AddServerTab = (rest == "paste") ? .paste : .catalog
            model.place = .servers
            servers.activeSheet = .addServer(initialTab: tab)
            try? await Task.sleep(for: .milliseconds(350))

        case "team-review":
            model.place = .servers
            await servers.reload(using: model)
            servers.openPendingReview(rest.isEmpty ? nil : rest)
            try? await Task.sleep(for: .milliseconds(250))

        case "team-accept":
            guard let pending = servers.reviewingTeam ?? servers.pendingTeams.first else {
                return probe.fail("no pending team to accept")
            }
            await servers.acceptPendingTeam(pending, app: model)
            try? await Task.sleep(for: .milliseconds(250))

        case "expect-pending-teams":
            let expected = Int(rest) ?? -1
            probe.check(
                servers.pendingTeams.count == expected,
                "pending teams is \(servers.pendingTeams.count), expected \(expected)"
            )

        default:
            return nil
        }
        return true
    }
}
