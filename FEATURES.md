# Feature inventory

Tracks the in-repo migration of Patchbay from its GPUI/Typecase shell (`crates/app`) to a native Swift 6 + SwiftUI/AppKit macOS shell (`crates/ffi` + `Sources/App/`) following [`CONTEXT.md`](CONTEXT.md), [`docs/design.md`](docs/design.md), and [`docs/visual-design.md`](docs/visual-design.md).

**Verdict** says where each row stands (`Pending` or `Built`, plus how it was verified: `crates/ffi` unit tests against `Core::in_memory()`, hidden light/dark drives via `scripts/check`, and inspected screenshots in `build/shots/`).

## 1. Shell, UniFFI bridge, commands & hidden Driver (Slice 0)

| # | Feature | Engine | Slice | Verdict | Verification & native Mac notes |
| --- | --- | --- | --- | --- | --- |
| 1.1 | `crates/ffi` (`patchbay-ffi` staticlib + `patchbay-bindgen` + `patchbay` CLI binary) wrapping `patchbay-core`, `patchbay-gateway`, `patchbay-cli`, `typecase-keychain` | core, gateway, cli | 0 | Built | Checked: 11 `patchbay-ffi` unit tests (`Core::in_memory()`, `Core::open_driven()`, hotkeys, links, CLI installer, query parser, crash reports) + `cargo clippy -D warnings` |
| 1.2 | XcodeGen `project.yml` (Swift 6, Sparkle `2.10.0`, `Localizable.xcstrings`, embedded & signed `Contents/Helpers/patchbay` + pre-UI CLI dispatch on `Contents/MacOS/Patchbay`) | cli, ffi | 0 | Built | Checked: `scripts/build` + `scripts/check` verifying both `Contents/MacOS/Patchbay --version` and `Contents/Helpers/patchbay --version` |
| 1.3 | Main window `RootView`: `NavigationSplitView` + single top-level `.toolbar` (`.unified`), gateway status `● 127.0.0.1:<port>` + Copy URL, contextual actions, `.searchable` filter (`⌘F`) | ffi, app | 0 | Built | Checked: `scripts/drives/shell.sh` light & dark (`expect-gateway listening`), shots `shell-light.png` / `shell-dark.png` inspected at real size |
| 1.4 | Sidebar grouped into **Gateway** (`Patch Bay`, `Servers`, `Clients`) and **Library** (`Skills`, `Agents`, `Instructions`) with SF Symbols and actionable-only badges | ffi, app | 0 | Built | Checked: `Core::overview()` unit tests + `place` navigation steps in `shell` drive |
| 1.5 | Single `AppCommands` registry (`CommandList.swift`, `CommandViews.swift`, `CommandKey.swift`, `CommandMenus.refreshBeforeKeys()`, `⌘K` Command Palette, `⌘/` Keys sheet, `KEYS.md`) | app | 0 | Built | Checked: `commands; shortcuts` (33/33 menu parity, zero duplicate shortcuts), `palette Add Server`, `run-command app.keys`, shots `palette-light/dark.png`, `keys-light/dark.png` |
| 1.6 | Hidden `Driver` + `DriverWindows` (`.accessory` policy, off-screen windows, `PATCHBAY_APPEARANCE=light\|dark`, zero focus theft) + `scripts/drive` & `scripts/check` | app | 0 | Built | Checked: `expect-ui-offscreen` (0 visible non-transparent windows on screen) in light and dark |

## 2. Servers, Secrets/OAuth, Service Catalog & Pending Team Reviews (Slice 1)

| # | Feature | Engine | Slice | Verdict | Verification & native Mac notes |
| --- | --- | --- | --- | --- | --- |
| 2.1 | Servers list (`52pt` rows, shape + color status glyphs `●` / `◌` / `◆` / `↗` / `▲` / `○`, stripped host/command summaries, team attribution, quiet switch, `server:`/`team:`/`is:` filter) | gateway, ffi | 1 | Built | Checked: `servers.rs` & `query.rs` unit tests + `scripts/drives/servers.sh` light/dark (`is:waiting`, `expect-server-count 2`) |
| 2.2 | Server detail: inline `Key required` / `Sign in needed` / `Failed` banner, plain selectable endpoint & namespace metadata with hover `Copy`, native sortable Tools `Table` & per-tool switches | core, gateway, ffi | 1 | Built | Checked: `pasting_a_server_extracts_secrets_into_memory_and_toggles_individual_tools` + `servers-key-required-light/dark.png`, `servers-tools-light/dark.png` |
| 2.3 | Add Server (`⌘N`) sheet (`Catalog` + `Paste Config or URL` tabs with live preview), Edit Server sheet (`ServerFields`), Remove Server, Import from Clients, Export Servers, Catalog JSON import/export | core, ffi | 1 | Built | Checked: `catalog_lists_builtin_services_and_adds_one_click_server` + `add-server-catalog-light/dark.png`, `add-server-paste-light/dark.png` |
| 2.4 | Team subscriptions (`Subscribe to a Team…`, `Subscribe to LiteLLM…`, `Init Team Repository…`, `Check Teams for Changes`, Remove Team) & unified syntax-colored TOML **Manifest Diff** for **Pending** updates | core, ffi | 1 | Built | Checked: `driven_core_accepts_pending_team_update_and_reloads_servers` + `scripts/drives/teams.sh` light/dark (`team-diff-light/dark.png`, `servers-team-accepted-light/dark.png`) |

## 3. Clients & Library — Skills, Agent Definitions & Instructions (Slice 2)

| # | Feature | Engine | Slice | Verdict | Verification & native Mac notes |
| --- | --- | --- | --- | --- | --- |
| 3.1 | Clients list grouped into **Installed** (expanded) and **Not Found on This Mac** (collapsed `DisclosureGroup` by default) | core, ffi | 2 | Built | Checked: `clients.rs` unit tests + `scripts/drives/clients.sh` light/dark (`clients-before-light/dark.png`, `clients-connected-light/dark.png`) |
| 3.2 | Client detail: connection header (`Connect` / `Disconnect`), **Take Over** unmanaged servers banner, `.formStyle(.grouped)` with Profile picker (`default`, named, `Custom selection…`), native 3-segment Layout picker (`Single Entry` \| `Per Server` \| `Compact`), selectable config path | core, gateway, ffi | 2 | Built | Checked: `clients_connect_change_layout_and_take_over_servers_in_memory` + `client-connect`, `client-layout`, `client-take-over` in `clients.sh` |
| 3.3 | Unified Library master-detail (`Skills`, `Agents`, `Instructions`): provenance subtitle, subtle amber shield dot only on unapproved **Findings**, `max 65ch` prose description, `Source` & `Path` grid, 2-column Clients checkboxes vs read-only store readers | core, ffi | 2 | Built | Checked: `library-skill-findings-light/dark.png`, `library-agent-light/dark.png`, `library-instruction-light/dark.png` |
| 3.4 | Line-grouped deduplicated **Audit Findings** (`Read before using` code callout with gutter line numbers & inline rule annotations), version-pinned `Approve`/`Revoke`, Add from source sheet, Check/Apply Updates with file diffs, Take Over & Remove | core, ffi | 2 | Built | Checked: `findings_on_the_same_line_deduplicate_into_one_callout_row_with_combined_rules`, `driven_library_lists_deduplicated_findings_and_approves_by_hash`, and `lib-approve` in `library.sh` |

## 4. Patch Bay (`Canvas`), Menu Bar Extra, Settings, Welcome & Cutover (Slice 3)

| # | Feature | Engine | Slice | Verdict | Verification & native Mac notes |
| --- | --- | --- | --- | --- | --- |
| 4.1 | Full-bleed `PatchBayView`: bead-blasted silver (Light) / black-anodized (Dark) faceplates, silkscreened legends (no yellow masking tape, no 3-button stack — compact `1-endpoint ▾` menu), 28×28pt TRS jacks, catenary leads (`patchbay_core::strand`) with motion-only `TimelineView`, `accessibilityReduceMotion`, 140ms hover isolation + HUD tag, keyboard & VoiceOver custom actions | core, ffi, app | 3 | Built | Checked: `rack.rs` unit tests + `scripts/drives/rack.sh` light/dark (`rack-light.png`, `rack-dark.png`) |
| 4.2 | Live `MenuBarExtra` (gateway status + Copy URL, direct attention actions for Secrets/Sign-in/Restart, active servers, Check Team Updates, Open Patchbay, Settings, Quit; template attention dot) & Carbon global shortcut (`⌃⌥⌘Space`) | ffi, app | 3 | Built | Checked: `MenuBarView.swift` + `hotkey.rs` unit tests + suppressed automatically during drives (`!Driver.isDriving`) |
| 4.3 | Native fixed-toolbar `Settings` (`⌘,`: `General`, `Gateway`, `Paths`, `Updates`) with `.formStyle(.grouped)`, CLI installer (`~/.local/bin/patchbay`), `patchbay://` URL links, `AppLog` & unseen crash report alert | core, ffi, app | 3 | Built | Checked: `settings_ffi.rs`, `cli_install.rs`, `links.rs`, `logs.rs` tests + `scripts/drives/settings.sh` off-screen light/dark (`settings-light/dark.png`) |
| 4.4 | `Welcome` window (first launch with no connected client, and `Help › Welcome to Patchbay`) & interactive non-destructive `Take the Tour` (`Help › Take the Tour`) | ffi, app | 3 | Built | Checked: `scripts/drives/welcome.sh` off-screen light/dark (`welcome-light/dark.png`, `tour-light/dark.png`) |
| 4.5 | Build/release cutover (`justfile`, `release.toml` Xcode project, `scripts/install-local.sh`, `scripts/media.sh`, CI, `AGENTS.md`, `DEVELOPMENT.md`), regenerate `docs/media/*.png`, and retire `crates/app` | workspace | 3 | Built | Checked: `crates/app` removed, `just check`, `scripts/check`, `just lint`, `just release-check`, and `docs/media/*.png` regenerated |
