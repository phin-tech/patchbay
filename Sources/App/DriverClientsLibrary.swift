// Automated driver steps for Slice 2: `Clients` (Connect, Layout segmented control, Take Over) and
// `Library` (`Skills`, `Agents`, `Instructions` selection, line-grouped Findings approval, and store readers).

import AppKit

@MainActor
enum DriverClientsLibrary {
    static func handle(
        _ word: String,
        _ rest: String,
        probe: Driver.Probe,
        window: NSWindow
    ) async -> Bool? {
        let model = probe.model

        switch word {
        case "client-select":
            await model.clients.reload(using: model)
            guard model.clients.clients.contains(where: { $0.slug == rest }) else {
                return probe.fail("no client \(rest)")
            }
            model.clients.selectClient(rest)
            try? await Task.sleep(for: .milliseconds(250))

        case "client-connect":
            await model.clients.connect(rest, app: model)
            try? await Task.sleep(for: .milliseconds(250))

        case "client-layout":
            let parts = rest.split(separator: " ").map(String.init)
            guard parts.count == 2 else { return probe.fail("client-layout <slug> <one-entry|per-server|compact>") }
            let layout: ClientLayoutMode = switch parts[1] {
            case "per-server": .perServer
            case "compact": .compact
            default: .oneEntry
            }
            await model.clients.setLayout(parts[0], layout: layout, app: model)
            try? await Task.sleep(for: .milliseconds(250))

        case "client-take-over":
            await model.clients.takeOver(rest, app: model)
            try? await Task.sleep(for: .milliseconds(250))

        case "expect-client-connected":
            let parts = rest.split(separator: " ").map(String.init)
            guard parts.count == 2,
                  let row = model.clients.clients.first(where: { $0.slug == parts[0] })
            else { return probe.fail("expect-client-connected <slug> <yes|no>") }
            let actual = row.connected ? "yes" : "no"
            probe.check(actual == parts[1], "\(parts[0]) connected is \(actual), expected \(parts[1])")

        case "expect-client-unmanaged":
            let parts = rest.split(separator: " ").map(String.init)
            guard parts.count == 2,
                  let row = model.clients.clients.first(where: { $0.slug == parts[0] })
            else { return probe.fail("expect-client-unmanaged <slug> <count>") }
            let expected = Int(parts[1]) ?? -1
            probe.check(
                row.unmanagedServers.count == expected,
                "\(parts[0]) unmanaged is \(row.unmanagedServers.count), expected \(expected)"
            )

        case "lib-select":
            let parts = rest.split(separator: " ", maxSplits: 1).map(String.init)
            guard parts.count == 2 else { return probe.fail("lib-select <skill|agent|instruction> <name>") }
            let kind = parseKind(parts[0])
            await model.library.reload(using: model)
            guard let found = model.library.items(for: kind).first(where: {
                $0.name == parts[1] || $0.folderOrKey == parts[1]
            }) else {
                return probe.fail("no \(parts[0]) named \(parts[1])")
            }
            model.library.select(found.id, for: kind)
            try? await Task.sleep(for: .milliseconds(250))

        case "lib-approve":
            let kind = currentKind(for: model.place)
            guard let item = model.library.selectedItem(for: kind) else {
                return probe.fail("no selected library item to approve")
            }
            await model.library.approveAudit(item: item, app: model)
            try? await Task.sleep(for: .milliseconds(250))

        case "expect-lib-findings":
            let parts = rest.split(separator: " ").map(String.init)
            guard parts.count == 2 else { return probe.fail("expect-lib-findings <skill|agent|instruction> <unapproved>") }
            let kind = parseKind(parts[0])
            guard let item = model.library.selectedItem(for: kind) else {
                return probe.fail("no selected \(parts[0])")
            }
            let expected = Int(parts[1]) ?? -1
            probe.check(
                Int(item.unapprovedFindingCount) == expected,
                "\(item.name) unapproved findings is \(item.unapprovedFindingCount), expected \(expected)"
            )

        case "herdr-select":
            let parts = rest.split(separator: " ", maxSplits: 1).map(String.init)
            guard parts.count == 2 else { return probe.fail("herdr-select <mod|layout> <name>") }
            let kind: HerdrKind = parts[0] == "layout" ? .layout : .mod
            await model.herdr.reload(using: model)
            guard let found = model.herdr.items.first(where: { $0.kind == kind && $0.name == parts[1] }) else {
                return probe.fail("no herdr \(parts[0]) named \(parts[1])")
            }
            model.herdr.select(found.id)
            try? await Task.sleep(for: .milliseconds(250))

        case "herdr-approve":
            guard let item = model.herdr.selectedItem else {
                return probe.fail("no selected herdr item to approve")
            }
            await model.herdr.approveAudit(item: item, app: model)
            try? await Task.sleep(for: .milliseconds(250))

        case "expect-herdr-warnings":
            guard let item = model.herdr.selectedItem else {
                return probe.fail("no selected herdr item")
            }
            let expected = Int(rest) ?? -1
            probe.check(
                Int(item.unapprovedWarningCount) == expected,
                "\(item.name) unapproved warnings is \(item.unapprovedWarningCount), expected \(expected)"
            )

        default:
            return nil
        }
        return true
    }

    private static func parseKind(_ raw: String) -> LibraryKind {
        switch raw {
        case "agent": .agent
        case "instruction": .instruction
        default: .skill
        }
    }

    private static func currentKind(for place: Place) -> LibraryKind {
        switch place {
        case .agents: .agent
        case .instructions: .instruction
        default: .skill
        }
    }
}
