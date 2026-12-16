// Native `Welcome` window (`Help › Welcome to Patchbay` and first launch when no clients are connected).

import SwiftUI

struct WelcomeView: View {
    let model: AppModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            HStack(spacing: 14) {
                Image(systemName: "cable.connector.horizontal")
                    .font(.system(size: 32, weight: .medium))
                    .foregroundStyle(Color.accentColor)
                VStack(alignment: .leading, spacing: 3) {
                    Text("Welcome to Patchbay")
                        .font(.system(size: 22, weight: .semibold))
                    Text("One local MCP gateway and shared skills library for every AI tool on your Mac.")
                        .font(.system(size: 13))
                        .foregroundStyle(.secondary)
                }
            }

            VStack(alignment: .leading, spacing: 12) {
                WelcomeStepRow(
                    symbol: "server.rack",
                    title: "Keep MCP servers and secrets in one place",
                    detail: "Servers run behind 127.0.0.1 with keys stored in Keychain, never in plain JSON files."
                )
                WelcomeStepRow(
                    symbol: "macwindow.on.rectangle",
                    title: "Connect Claude Code, Codex, Cursor, and more",
                    detail: "Each client gets one clean gateway entry or per-server endpoints."
                )
                WelcomeStepRow(
                    symbol: "book.closed",
                    title: "Share skills, agents, and instructions safely",
                    detail: "Audit findings highlight risky shell commands or hidden text before you use them."
                )
            }

            Spacer()

            HStack {
                Button("Take the Tour") {
                    model.startTour()
                    dismiss()
                }
                .buttonStyle(.bordered)

                Spacer()

                Button("Connect a Client") {
                    model.place = .clients
                    dismiss()
                }
                .buttonStyle(.bordered)

                Button("Get Started") {
                    dismiss()
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(28)
        .frame(width: 560, height: 400)
    }
}

private struct WelcomeStepRow: View {
    let symbol: String
    let title: String
    let detail: String

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: symbol)
                .font(.system(size: 16))
                .foregroundStyle(Color.accentColor)
                .frame(width: 24, alignment: .center)
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(.system(size: 13, weight: .semibold))
                Text(detail)
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}
