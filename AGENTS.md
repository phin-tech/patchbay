# Patchbay

Patchbay is a native macOS app with a Swift 6 + SwiftUI/AppKit front end (`Sources/App/`) over a Rust core
(`crates/core`, `crates/gateway`, `crates/cli`) bridged via UniFFI (`crates/ffi` -> `Generated/`). Read `CONTEXT.md`
before naming anything, and `docs/visual-design.md` before changing UI.

## Where things are

- `Sources/App/Commands/` (`CommandList.swift`, `CommandViews.swift`, `CommandKey.swift`, `Palette.swift`): every
  Command, in `AppCommands.all`, driving the menu bar, row context menus, toolbar buttons, Command Palette (⌘K),
  and Keys sheet (⌘/). `Driver` (`commands; shortcuts`) enforces 1:1 parity between `AppCommands.all` and the menu bar.
- `Sources/App/SettingsWindowView.swift` and `crates/ffi/src/settings_ffi.rs`: native fixed-toolbar Settings (⌘,)
  over `patchbay_core::Settings` (`~/.config/patchbay/config.toml`), beside `patchbay.toml`.
- `Sources/App/Localizable.xcstrings`: localized strings.
- `crates/core/src/database.rs`: SQLite, with migrations.
- `crates/core/src/skills/`: skills, installed into the store and lock the `skills` CLI (skills.sh) uses;
  `crates/ffi/src/library.rs` & `Sources/App/LibraryViews.swift` render `Skills`, `Agents`, and `Instructions` with
  line-grouped audit **Findings**. Tests give it a stand-in home (`Folders::new`), never the real `~/.agents`.
- `crates/core/src/subscription.rs`: teams kept from a git repository, `patchbay.lock`, checking and accepting;
  `crates/ffi/src/teams.rs` & `Sources/App/ServersViews.swift` (`PendingTeamDiffView`) review diffs before accepting.
- `Sources/App/MenuBarView.swift` & `Sources/App/Around.swift`: `MenuBarExtra` and global Carbon shortcut (`hotkey`).
- `Sources/App/WelcomeView.swift` & `Sources/App/TourOverlay.swift`: Welcome window and interactive non-destructive tour.
- `crates/ffi/src/logs.rs`: logging to stderr and `~/Library/Logs/tech.phin.patchbay/`, plus panic crash reports.
- `crates/ffi/src/links.rs` & `Sources/App/Around.swift`: `patchbay:` links.
- `Sources/App/UpdateChecker.swift`: Sparkle 2.10.0.
- `crates/cli` & `crates/ffi/src/bin/patchbay.rs`: the command line (`Contents/MacOS/Patchbay` and `Contents/Helpers/patchbay`).
- `DEVELOPMENT.md`: building, checking, CI, releasing.

## Done

The change is done when these pass, and your report names any you did not run:

- `just check` (or `cargo test --workspace` + `scripts/check`): formatting, clippy, workspace tests, XcodeGen/Swift 6 build, and every light/dark drive.
- `just lint` for a new dependency: its licence has to be in `deny.toml`.
- Inspect `build/shots/*.png` in light and dark at real window size for anything visible.
- `just release-check` for changes to `release.toml` or `scripts/release`.

Write test names as sentences saying what the app does. Comments say why, in plain sentences.

## Seeing the GUI

The maintainer works alongside you, so GUI runs stay hidden and leave focus alone. Ask before any run that needs the
foreground.

- `scripts/drive <light|dark> "<steps>"` runs Patchbay off-screen in `.accessory` mode using isolated temp
  `PATCHBAY_HOME` and `Core::open_driven`, saving frames to `build/shots/*.png`.
- `PATCHBAY_SHOT_TEAM=1` subscribes the drive to a team in a local repository beside it, then commits a change.
- Drives use `Core::in_memory()` / temp folders and never touch real configs or Keychain.
- Hidden frames don't show a selection highlight.
- Check layout at the window's real size. A larger frame hides clipping.

## Gotchas

- A key bound in a view's context reaches every text field inside the view too, and takes the letter before the field
  sees it: `o` bound to a Command makes `o` impossible to type in a search box there. The main view keeps its context
  only while it has focus itself; a view of your own with single-letter keys and a text field needs the same.
- `use gpui_kit::*` in a test module shadows `#[test]` and fails with a recursion limit error. Import names from `super`
  instead.
- The kit's `Input` fills whatever height it's offered, so give it a fixed height. It also binds `tab` and `escape`, so
  overriding them takes a binding on `Parent > Input`.
- `cargo test` leaves `target/debug/patchbay` stale. Run `cargo build` before trying that binary.
- Text the app shows goes through `t!("The English text")` (`rust_i18n::t`), with `%{name}` for what goes in it:
  `t!("Save the changes to “%{name}”?", name = title)`. The English is the key, and what shows until someone
  translates it. GPUI finds the Window menu by its English name, so that one stays as it is.
- Errors: `thiserror` enums in the core, where a caller may match on them; `anyhow` in the app, with `.context(…)`
  saying what was being done, shown with `{error:#}`.
- Text output, file formats and reports are tested with `insta::assert_snapshot!`; `just review` accepts a change.
- `just inspect` runs the app with the element inspector (⌥⌘I): click anything to see its layout, style and source.
- Log with `tracing::info!` and friends, not `eprintln!`, so it reaches the log file. `PATCHBAY_LOG=debug`
  shows more.
- Unsafe code is denied in the workspace (`Cargo.toml`'s lints); a module that needs the Objective-C runtime says so
  with `#![expect(unsafe_code, reason = …)]`, as `update.rs` does, and each block with a `// SAFETY:` comment.
- Colours come from Typecase's themes, chosen in Settings ▸ Appearance. Views take them from `cx.theme()`, and text
  sizes from the theme or rems, so the text size in Settings reaches them; a fixed width that holds text should grow with it too.
  The patch bay is the one exception: its hardware keeps its own two finishes (`Look` in `view/rack/mod.rs`), light and
  dark, whatever the theme, and only its lights take theme colours.
- A window of a new kind hands the Commands it doesn't run to `commands::run`, as Settings does, or the menus do
  nothing while it has focus.
- Anything reached with the mouse should be a Command in a menu, which puts it in the palette as well.
- macOS adds Enter Full Screen to the View menu itself, so there's no menu item for `window.fullscreen`, only ⌃⌘F.
- `gpui-kit` is pinned exactly, and its GPUI snapshot's API moves. Bump it on its own, with `rust-toolchain.toml` if it
  needs that. If the kit itself needs changing, copy the crate to `vendor/`, add it under `[patch.crates-io]`, exclude
  `vendor` from the workspace and mark each change, so it can be reapplied at the next bump.
- `release.toml`'s `[cargo]` copies one binary into the bundle, named after the package. Anything else the app needs at
  run time has to be compiled in (`include_str!`, `include_bytes!`).
- Files the app keeps (settings, state, documents) are written with `write_atomically` from the core, so a crash
  midway never leaves half a file.
- `.ci.star`'s steps get a clean environment. A step that needs a variable sets it in its `env`.
- The release tool is app-release, a separate repository pinned in `scripts/release/pyproject.toml`; change it there.

## Releases

The maintainer releases with `just ship patch|minor|major|beta`; leave releases, version bumps and pushes to them unless
asked. Every release recipe takes `--dry-run`.
