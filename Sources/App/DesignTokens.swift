// Semantic color tokens, status indicators, and typography helpers from docs/visual-design.md (§4).
// Outside the Patch bay, Patchbay uses macOS dynamic semantic colors exclusively—no warm-cream window backgrounds
// and no custom accent overrides.

import AppKit
import SwiftUI

enum StatusPalette {
    /// Healthy / connected signal: Light #1A7F37 (5.1:1), Dark #3FB950 (7.4:1).
    static let running = Color(nsColor: dynamicColor(
        light: (0x1A, 0x7F, 0x37),
        dark: (0x3F, 0xB9, 0x50),
        highContrastLight: (0x11, 0x63, 0x29),
        highContrastDark: (0x56, 0xD3, 0x64)
    ))

    /// Action required (`Needs a secret`, `Sign in needed`, `Pending` team update): Light #9A5B00 (5.0:1), Dark #F0A020 (8.2:1).
    static let attention = Color(nsColor: dynamicColor(
        light: (0x9A, 0x5B, 0x00),
        dark: (0xF0, 0xA0, 0x20),
        highContrastLight: (0x7A, 0x46, 0x00),
        highContrastDark: (0xFF, 0xB7, 0x4D)
    ))

    /// Server crash / destructive / audit Finding gutter: Light #C92A2A (5.6:1), Dark #FF6B6B (6.1:1).
    static let danger = Color(nsColor: dynamicColor(
        light: (0xC9, 0x2A, 0x2A),
        dark: (0xFF, 0x6B, 0x6B),
        highContrastLight: (0xA6, 0x1E, 0x1E),
        highContrastDark: (0xFF, 0x87, 0x87)
    ))
}

enum RackPalette {
    struct Finish: Sendable {
        let panelTop: Color
        let panelBottom: Color
        let panelBorder: Color
        let specularEdge: Color
        let cavity: Color
        let cavityHeading: Color
        let rail: Color
        let printPrimary: Color
        let printSecondary: Color
        let keycapFill: Color
        let keycapStroke: Color
        let jackHousing: Color
        let jackBore: Color
    }

    static func finish(for colorScheme: ColorScheme) -> Finish {
        if colorScheme == .dark {
            // Black anodized aluminum faceplate (#2B2D31 -> #222428, print #E6E8EC 11.8:1).
            Finish(
                panelTop: Color(red: 0x2B / 255.0, green: 0x2D / 255.0, blue: 0x31 / 255.0),
                panelBottom: Color(red: 0x22 / 255.0, green: 0x24 / 255.0, blue: 0x28 / 255.0),
                panelBorder: Color.black.opacity(0.65),
                specularEdge: Color.white.opacity(0.15),
                cavity: Color(red: 0x0E / 255.0, green: 0x0F / 255.0, blue: 0x12 / 255.0),
                cavityHeading: Color(red: 0xA8 / 255.0, green: 0xAE / 255.0, blue: 0xB8 / 255.0),
                rail: Color(red: 0x1B / 255.0, green: 0x1D / 255.0, blue: 0x21 / 255.0),
                printPrimary: Color(red: 0xE6 / 255.0, green: 0xE8 / 255.0, blue: 0xEC / 255.0),
                printSecondary: Color(red: 0xA0 / 255.0, green: 0xA6 / 255.0, blue: 0xB0 / 255.0),
                keycapFill: Color.white.opacity(0.06),
                keycapStroke: Color.white.opacity(0.16),
                jackHousing: Color(red: 0x3A / 255.0, green: 0x3E / 255.0, blue: 0x45 / 255.0),
                jackBore: Color(red: 0x09 / 255.0, green: 0x0A / 255.0, blue: 0x0C / 255.0)
            )
        } else {
            // Bead-blasted silver aluminum faceplate (#E4E6EA -> #CFD3D9, print #1C1E22 11.2:1).
            Finish(
                panelTop: Color(red: 0xE4 / 255.0, green: 0xE6 / 255.0, blue: 0xEA / 255.0),
                panelBottom: Color(red: 0xCF / 255.0, green: 0xD3 / 255.0, blue: 0xD9 / 255.0),
                panelBorder: Color.black.opacity(0.22),
                specularEdge: Color.white.opacity(0.75),
                cavity: Color(red: 0x1A / 255.0, green: 0x1C / 255.0, blue: 0x1F / 255.0),
                cavityHeading: Color(red: 0xB8 / 255.0, green: 0xBE / 255.0, blue: 0xC8 / 255.0),
                rail: Color(red: 0x32 / 255.0, green: 0x35 / 255.0, blue: 0x3B / 255.0),
                printPrimary: Color(red: 0x1C / 255.0, green: 0x1E / 255.0, blue: 0x22 / 255.0),
                printSecondary: Color(red: 0x49 / 255.0, green: 0x4E / 255.0, blue: 0x57 / 255.0),
                keycapFill: Color.black.opacity(0.05),
                keycapStroke: Color.black.opacity(0.16),
                jackHousing: Color(red: 0x8F / 255.0, green: 0x95 / 255.0, blue: 0x9E / 255.0),
                jackBore: Color(red: 0x14 / 255.0, green: 0x16 / 255.0, blue: 0x19 / 255.0)
            )
        }
    }

    /// Studio patch-cord satin finishes (`docs/visual-design.md` §4.1).
    static let leads: [Color] = [
        Color(red: 0xC8 / 255.0, green: 0x43 / 255.0, blue: 0x32 / 255.0), // Vermilion
        Color(red: 0xD4 / 255.0, green: 0x84 / 255.0, blue: 0x2A / 255.0), // Ochre
        Color(red: 0x2E / 255.0, green: 0x8B / 255.0, blue: 0x57 / 255.0), // Forest
        Color(red: 0x34 / 255.0, green: 0x68 / 255.0, blue: 0xC0 / 255.0), // Cobalt
        Color(red: 0x7B / 255.0, green: 0x52 / 255.0, blue: 0xAB / 255.0), // Plum
        Color(red: 0x23 / 255.0, green: 0x8E / 255.0, blue: 0x8E / 255.0), // Teal
    ]

    /// Hard-wired store-reader lead finish: Slate #646A73.
    static let hardWiredLead = Color(red: 0x64 / 255.0, green: 0x6A / 255.0, blue: 0x73 / 255.0)

    static func leadColor(at index: Int) -> Color {
        leads[abs(index) % leads.count]
    }
}

private func dynamicColor(
    light: (UInt8, UInt8, UInt8),
    dark: (UInt8, UInt8, UInt8),
    highContrastLight: (UInt8, UInt8, UInt8),
    highContrastDark: (UInt8, UInt8, UInt8)
) -> NSColor {
    NSColor(name: nil) { appearance in
        let isDark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        let highContrast = NSWorkspace.shared.accessibilityDisplayShouldIncreaseContrast
        let rgb = switch (isDark, highContrast) {
        case (false, false): light
        case (false, true): highContrastLight
        case (true, false): dark
        case (true, true): highContrastDark
        }
        return NSColor(
            srgbRed: CGFloat(rgb.0) / 255.0,
            green: CGFloat(rgb.1) / 255.0,
            blue: CGFloat(rgb.2) / 255.0,
            alpha: 1.0
        )
    }
}

func copyToPasteboard(_ text: String) {
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString(text, forType: .string)
}

/// Plain selectable technical value (`SF Mono Regular 12pt`, `monospacedDigit`) with quiet icon actions and no grey
/// lozenge background (`docs/visual-design.md` §4.3).
struct TechnicalValueRow: View {
    let label: String
    let value: String
    var revealPath: String? = nil
    @State private var copied = false

    var body: some View {
        GridRow(alignment: .firstTextBaseline) {
            Text(label)
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
                .gridColumnAlignment(.trailing)
            HStack(spacing: 6) {
                Text(verbatim: value)
                    .font(.system(size: 12, design: .monospaced))
                    .monospacedDigit()
                    .foregroundStyle(.primary)
                    .textSelection(.enabled)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Button {
                    copyToPasteboard(value)
                    copied = true
                    Task {
                        try? await Task.sleep(for: .seconds(1.2))
                        copied = false
                    }
                } label: {
                    Image(systemName: copied ? "checkmark" : "doc.on.doc")
                        .font(.system(size: 11))
                        .foregroundStyle(copied ? StatusPalette.running : .secondary)
                        .frame(width: 20, height: 20)
                }
                .buttonStyle(.plain)
                .help("Copy \(label)")
                .accessibilityLabel("Copy \(label)")

                if let revealPath {
                    Button {
                        if !Driver.isDriving {
                            NSWorkspace.shared.activateFileViewerSelecting([URL(filePath: revealPath)])
                        }
                    } label: {
                        Image(systemName: "folder")
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                            .frame(width: 20, height: 20)
                    }
                    .buttonStyle(.plain)
                    .help("Reveal in Finder")
                    .accessibilityLabel("Reveal \(label) in Finder")
                }
            }
        }
    }
}
