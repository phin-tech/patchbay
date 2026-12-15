// Non-destructive interactive `Take the Tour` overlay over `RootView` (`Help › Take the Tour`).

import SwiftUI

struct TourStep {
    let place: Place
    let title: String
    let message: String
}

private let tourSteps: [TourStep] = [
    TourStep(
        place: .patchBay,
        title: "The Patch Bay",
        message: "See every AI client on the left patched to your MCP servers and shared skills on the right. Drag or click jacks to patch or unplug cables."
    ),
    TourStep(
        place: .servers,
        title: "Servers & Team Layers",
        message: "Add servers from the Catalog or by pasting JSON/URLs, save secrets into Keychain, toggle individual tools, and review pending team updates as TOML diffs."
    ),
    TourStep(
        place: .clients,
        title: "Clients",
        message: "Connect Claude Code, Codex, Cursor, or pi to your gateway, choose Single Entry, Per Server, or Compact layout, and take over unmanaged servers."
    ),
    TourStep(
        place: .skills,
        title: "Library",
        message: "Manage Skills, Agent definitions, and Instructions in one store, link clients, and inspect line-grouped audit findings before approving."
    ),
]

struct TourOverlay: View {
    @Bindable var model: AppModel

    var body: some View {
        if let index = model.tourStepIndex, tourSteps.indices.contains(index) {
            let step = tourSteps[index]
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Text("Tour · \(index + 1) of \(tourSteps.count)")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(.secondary)
                    Spacer()
                    Button("Done") {
                        model.tourStepIndex = nil
                    }
                    .buttonStyle(.plain)
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                }

                Text(step.title)
                    .font(.system(size: 15, weight: .semibold))

                Text(step.message)
                    .font(.system(size: 12.5))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)

                HStack {
                    if index > 0 {
                        Button("Previous") {
                            let prev = index - 1
                            model.tourStepIndex = prev
                            model.place = tourSteps[prev].place
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                    }
                    Spacer()
                    if index + 1 < tourSteps.count {
                        Button("Next") {
                            let next = index + 1
                            model.tourStepIndex = next
                            model.place = tourSteps[next].place
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)
                    } else {
                        Button("Finish") {
                            model.tourStepIndex = nil
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)
                    }
                }
            }
            .padding(16)
            .frame(width: 360)
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).stroke(.separator, lineWidth: 1))
            .shadow(color: .black.opacity(0.18), radius: 14, y: 6)
            .padding(20)
            .onAppear {
                model.place = step.place
            }
        }
    }
}
