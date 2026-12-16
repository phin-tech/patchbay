// Floating approval panel shown when an MCP client calls a tool whose policy is set to Ask.

import AppKit
import SwiftUI
import UserNotifications

extension PendingApprovalView: Identifiable {}

@MainActor
final class ToolApprovalWindowController {
    static let shared = ToolApprovalWindowController()

    private var panel: NSPanel?
    private var hostingController: NSHostingController<ToolApprovalView>?
    private let notifier = ToolApprovalNotifier()

    func sync(approvals: [PendingApprovalView], app: AppModel) {
        guard !Driver.isDriving else { return }
        notifier.sync(approvals: approvals, app: app)
        guard !approvals.isEmpty else {
            panel?.orderOut(nil)
            return
        }

        let rootView = ToolApprovalView(approvals: approvals, model: app)
        if let hostingController {
            hostingController.rootView = rootView
        } else {
            let controller = NSHostingController(rootView: rootView)
            hostingController = controller

            let newPanel = NSPanel(
                contentRect: NSRect(x: 0, y: 0, width: 480, height: 340),
                styleMask: [.titled, .closable, .fullSizeContentView],
                backing: .buffered,
                defer: false
            )
            newPanel.title = "Tool Approval Required"
            newPanel.isFloatingPanel = true
            newPanel.level = .floating
            newPanel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
            newPanel.isReleasedWhenClosed = false
            newPanel.hidesOnDeactivate = false
            newPanel.contentViewController = controller
            newPanel.center()
            panel = newPanel
        }

        if let panel, !panel.isVisible {
            panel.center()
            panel.orderFrontRegardless()
        }
    }

    func bringToFront() {
        NSApp.activate()
        panel?.center()
        panel?.orderFrontRegardless()
    }
}

@MainActor
private final class ToolApprovalNotifier: NSObject, UNUserNotificationCenterDelegate {
    private static let categoryId = "PATCHBAY_TOOL_APPROVAL"
    private static let allowOnceActionId = "ALLOW_ONCE"
    private static let allowSessionActionId = "ALLOW_SESSION"
    private static let denyActionId = "DENY"

    private var configured = false
    private var notifiedIds: Set<UInt64> = []
    private weak var app: AppModel?

    private var canUseNotificationCenter: Bool {
        !Driver.isDriving && Bundle.main.bundleIdentifier != nil
    }

    private func configureIfNeeded() {
        guard !configured, canUseNotificationCenter else { return }
        configured = true
        let center = UNUserNotificationCenter.current()
        center.delegate = self

        let allowOnce = UNNotificationAction(
            identifier: Self.allowOnceActionId,
            title: "Allow Once",
            options: []
        )
        let allowSession = UNNotificationAction(
            identifier: Self.allowSessionActionId,
            title: "Allow for Session",
            options: []
        )
        let deny = UNNotificationAction(
            identifier: Self.denyActionId,
            title: "Deny",
            options: [.destructive]
        )
        let category = UNNotificationCategory(
            identifier: Self.categoryId,
            actions: [allowOnce, allowSession, deny],
            intentIdentifiers: [],
            options: []
        )
        center.setNotificationCategories([category])
        center.requestAuthorization(options: [.alert, .sound]) { _, _ in }
    }

    func sync(approvals: [PendingApprovalView], app: AppModel) {
        self.app = app
        guard canUseNotificationCenter else { return }
        let center = UNUserNotificationCenter.current()
        let activeIds = Set(approvals.map(\.id))

        let resolvedIds = notifiedIds.subtracting(activeIds)
        if !resolvedIds.isEmpty {
            let identifiers = resolvedIds.map { Self.notificationId(for: $0) }
            center.removeDeliveredNotifications(withIdentifiers: identifiers)
            center.removePendingNotificationRequests(withIdentifiers: identifiers)
            notifiedIds.subtract(resolvedIds)
        }

        guard !approvals.isEmpty else { return }
        configureIfNeeded()

        for item in approvals where !notifiedIds.contains(item.id) {
            notifiedIds.insert(item.id)
            let content = UNMutableNotificationContent()
            content.title = "Approve \(item.server) › \(item.tool)?"
            if let description = item.description, !description.isEmpty {
                content.body = description
            } else {
                content.body = "An MCP client wants to run \(item.namespacedName)."
            }
            content.sound = .default
            content.categoryIdentifier = Self.categoryId
            content.userInfo = ["approvalId": item.id]

            let request = UNNotificationRequest(
                identifier: Self.notificationId(for: item.id),
                content: content,
                trigger: nil
            )
            center.add(request)
        }
    }

    private static func notificationId(for id: UInt64) -> String {
        "patchbay.tool-approval.\(id)"
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        [.banner, .sound]
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse
    ) async {
        let actionId = response.actionIdentifier
        let approvalId = response.notification.request.content.userInfo["approvalId"] as? UInt64
        await MainActor.run {
            guard let app = self.app else { return }
            if let approvalId {
                switch actionId {
                case Self.allowOnceActionId:
                    Task { await app.respondToApproval(id: approvalId, decision: .allowOnce) }
                    return
                case Self.allowSessionActionId:
                    Task { await app.respondToApproval(id: approvalId, decision: .allowForSession) }
                    return
                case Self.denyActionId:
                    Task { await app.respondToApproval(id: approvalId, decision: .deny) }
                    return
                default:
                    break
                }
            }
            ToolApprovalWindowController.shared.bringToFront()
        }
    }
}

struct ToolApprovalView: View {
    let approvals: [PendingApprovalView]
    let model: AppModel

    private var current: PendingApprovalView? {
        approvals.first
    }

    var body: some View {
        if let item = current {
            VStack(alignment: .leading, spacing: 14) {
                HStack(alignment: .top, spacing: 10) {
                    Image(systemName: "hand.raised.fill")
                        .font(.system(size: 20))
                        .foregroundStyle(StatusPalette.attention)
                        .padding(.top, 2)

                    VStack(alignment: .leading, spacing: 3) {
                        HStack(spacing: 8) {
                            Text("Approve tool call?")
                                .font(.system(size: 14, weight: .semibold))
                            if approvals.count > 1 {
                                Text("\(approvals.count) pending")
                                    .font(.system(size: 11, weight: .medium))
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(StatusPalette.attention.opacity(0.15), in: Capsule())
                                    .foregroundStyle(StatusPalette.attention)
                            }
                        }
                        HStack(spacing: 6) {
                            Text(verbatim: item.server)
                                .font(.system(size: 12, weight: .medium))
                                .foregroundStyle(.secondary)
                            Text("›")
                                .foregroundStyle(.tertiary)
                            Text(verbatim: item.tool)
                                .font(.system(size: 12, weight: .semibold, design: .monospaced))
                        }
                    }
                    Spacer()
                    if item.destructive == true {
                        Text("Destructive")
                            .font(.system(size: 11, weight: .medium))
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(Color.red.opacity(0.14), in: Capsule())
                            .foregroundStyle(.red)
                    } else {
                        Text(item.readOnly ? "Read" : "Write")
                            .font(.system(size: 11, weight: .medium))
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(
                                (item.readOnly ? Color.secondary : StatusPalette.attention).opacity(0.14),
                                in: Capsule()
                            )
                            .foregroundStyle(item.readOnly ? .secondary : StatusPalette.attention)
                    }
                }

                if let description = item.description, !description.isEmpty {
                    Text(description)
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }

                VStack(alignment: .leading, spacing: 6) {
                    Text("Arguments")
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(.secondary)
                    ScrollView {
                        Text(verbatim: item.argumentsJson)
                            .font(.system(size: 11.5, design: .monospaced))
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(10)
                    }
                    .frame(minHeight: 84, maxHeight: 160)
                    .background(.quaternary.opacity(0.45), in: RoundedRectangle(cornerRadius: 6))
                }

                Divider()

                HStack(spacing: 8) {
                    Button("Deny") {
                        Task { await model.respondToApproval(id: item.id, decision: .deny) }
                    }
                    .keyboardShortcut(.cancelAction)

                    Spacer()

                    Button("Allow for Session") {
                        Task { await model.respondToApproval(id: item.id, decision: .allowForSession) }
                    }

                    Button("Allow Once") {
                        Task { await model.respondToApproval(id: item.id, decision: .allowOnce) }
                    }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                }
            }
            .padding(18)
            .frame(minWidth: 460, idealWidth: 480)
        }
    }
}
