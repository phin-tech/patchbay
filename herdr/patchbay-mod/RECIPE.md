# Patchbay

A Herdr side panel and tab-bar button for [Patchbay](https://github.com/phin-tech/patchbay): inspect your MCP servers, skills (global and project), agent definitions, standing instructions, connected AI clients, and team subscriptions without leaving Herdr.

Install directly from this repository by asking an agent inside Herdr:

```text
Read ~/.config/herdr-app/AGENTS.md, then add this mod: https://github.com/phin-tech/patchbay/tree/main/herdr/patchbay-mod
```

The toggle button and side panel merge into your active Herdr layout; nothing else in your window changes.

![Patchbay](preview.png)

## What you see

- A 118px **Patchbay** toggle button beside the tab bar (`sheet-tabs` or `tabs`) with the monochrome Patchbay jack-and-cable mark, active highlight when open, and a subtle status dot when audit findings, updates, or team changes wait.
- A 400px side panel (`patchbay-panel`, resizable from 380 to 720px) outside the per-space `panel` stack.
- A 44px header showing the Patchbay mark, current project folder or `Global` pill, `patchbay` CLI version, refresh button, and close button.
- Four tabs: **Overview**, **Library**, **Clients**, and **Teams**.
  - **Overview** shows a status verdict card (ready, items needing attention, updates waiting, team changes, or gateway offline), action buttons (**Check updates**, **Audit**, **Install**), a 2×3 grid of clickable counts (**Skills**, **Agents**, **Instructions**, **Servers**, **Clients**, **Teams**), and a **Waiting for you** list.
  - **Library** switches between **Skills**, **Agents**, **Rules** (instructions), and **Servers**, with a filter box, an **Install** button, and an **All · Proj · Glob** scope switch for skills when the active space's folder has `.agents/skills` or `skills-lock.json`. Clicking any row expands an inline Markdown preview (`SKILL.md`, agent/instruction `.md`, or server status & tools with secrets redacted) with **Update**, **Audit**, and **Remove** actions.
  - **Clients** lists every AI client Patchbay knows (`connected`, `not connected`, `not installed`) with one-click **Connect** / **Disconnect** buttons.
  - **Teams** lists subscribed git / LiteLLM teams with their accepted commit, **Check teams**, **Add team**, and **Review & Accept** for pending team changes.
- A 32px notice strip during operations or after an outcome, and a 34px footer showing last refresh time and connected client count.
- Confirmation and workflow overlays for **Install** (fetches source and displays audit warnings before installing), **Audit** (shows findings with file/line/excerpt and hands off to the active Herdr agent via `hc send`), **Remove**, **Team update** (displays exact diff and commit hash before `--accept <commit>`), and **Add team**.
- Uses Herdr theme tokens (`surface`, `chrome`, `canvas`, `raised`, `hover`, `selected`, `border`, `foreground`, `muted`, `dim`, `accent`, `solid`, `solid_foreground`, `working`, `blocked`, `done`) and fonts so it follows every light and dark theme.

## How it behaves

- Clicking the **Patchbay** tab-bar button toggles `patchbay-panel`; clicking the header close button hides it. Open/closed state is kept by the layout and survives space switches and restarts.
- The panel follows the active space's machine and focused terminal's `cwd`, automatically enabling project scope for skills when `.agents/skills` or `skills-lock.json` is found in the folder or its ancestors (stopping before `$HOME`).
- Refreshes every 20 seconds while open and visible; pauses when the Herdr window is hidden or minimized (`window()?.visible === false`) and resumes when shown.
- Runs `patchbay ... --json` for structured reads; long-running git operations (`add`, `check`, `update`, `teams check/update`) run as detached jobs so Herdr's 30-second exec timeout never aborts them.
- Team updates and subscriptions always preview the exact manifest diff and commit hash before running `--accept <commit>`, matching Patchbay's security model.
- Audit handoffs compose a structured prompt with the item's path and findings and send it to the focused (or first live) Herdr agent via `hc send`, then focus that agent.

## Built from

This is a standalone Herdr mod share folder (`mods/patchbay/`, this `RECIPE.md`, and `preview.png`). It contains no `layouts/`.

### Add to the existing window

Read `~/.config/herdr-app/AGENTS.md` and the files under `mods/patchbay/` first.

1. Tell the person that this mod runs local programs (`patchbay`, `sh`, `hc`), reaches git repositories when checking or installing skills/agents/instructions/teams, and reads skill/agent/instruction files outside its own folder for preview.
2. Copy `mods/patchbay/` to `~/.config/herdr-app/mods/patchbay/`. If an unrelated mod already uses the name `patchbay`, follow Herdr's rename procedure (and rewrite `mods/patchbay/` asset paths and `mod: "patchbay"` overlay calls).
3. Inspect the active layout. If it is a Herdr-shipped layout (`main`, `terminals`, `win98`), clone it first with `layout.clone`; otherwise edit only the two Patchbay nodes in the user's layout, preserving all existing sidebars, status bars, themes, and keys.
4. Add this toggle block beside the existing tab bar (the block whose mod is `sheet-tabs` or `tabs`; wrap the tab bar in a `row` if needed):

   ```json
   {
     "id": "patchbay-toggle",
     "type": "block",
     "content": { "mod": "patchbay", "props": { "role": "toggle" } },
     "size": { "px": 118 }
   }
   ```

   On Linux and Windows with `"titlebar": "none"`, place the toggle to the left of the tab bar and add `"side": "left"` to its `props` so window controls stay at the far right.

5. Add this panel column beside the work area, **outside** the per-space Files/Changes `panel` stack:

   ```json
   {
     "id": "patchbay-panel",
     "type": "column",
     "children": [
       { "id": "patchbay", "type": "block", "content": { "mod": "patchbay" } }
     ],
     "size": { "px": 400 },
     "min": 380,
     "max": 720
   }
   ```

   Reuse these nodes if they already belong to `patchbay`; do not append duplicates. The toggle and close button expect `patchbay-panel` as the panel node ID.
6. Run `herdr-app check ~/.config/herdr-app/mods/patchbay` and try toggling the panel in Herdr.

### Modules and dependencies

- `mod.json`: registers the mod (`place: "none"`, `focusable: true`) and adds **Toggle Patchbay panel** to the command palette.
- `main.js`: GPUI-kit `View` implementing `toggle`, default panel, and overlay dialog roles (`install`, `remove`, `audit`, `team-update`, `team-add`).
- `model.js`: pure data transforms, JSON parsing, filtering, grouping, verdict calculation, secret redaction, and shell snippets (no Herdr imports; tested with `node --test`).
- `jobs.js`: shell adapter, remote per-machine concurrency limiter (cap of 4 in-flight calls), and detached job runner (drops `HC_SCOPE` and polls a temp result directory).
- `channel.js`: shared-state request queue, machine locks, and notices between overlay dialogs and the panel.
- `loader.js`: parallel `patchbay ... --json` readers and 60 KiB capped file previews.
- `operations.js`: mutations (`add`, `update`, `remove`, `connect`/`disconnect`, `teams update --accept`, `teams add --accept`).
- `version.js`, `mark.svg`, `icons/*.svg`: version metadata and monochrome vector icons.
- Herdr APIs: `exec`, `hc`, `run`, `spaces`, `agents`, `focused`, `shared`, `setShared`, `theme`, `settings`, `layout`, `window`, `checking`, `openOverlay`, `closeOverlay`, `nextCommand`, `readTextFile`, `props`.
- Programs: `patchbay` (looked up on `PATH`, `/Applications/Patchbay.app/Contents/MacOS/patchbay`, `~/Applications/Patchbay.app/Contents/MacOS/patchbay`, `/opt/homebrew/bin/patchbay`, `/usr/local/bin/patchbay`, `~/.local/bin/patchbay`), `sh`, and `hc`.

## Watch out

- **Requires `patchbay` with `--json` support** (included in this repository's `patchbay-cli`).
- Keep `patchbay-panel` outside the per-space `panel` stack; otherwise switching spaces restores that stack and hides the panel.
- `init()` guards side effects with `if (checking()) return;` so `herdr-app check` never spawns `patchbay` or timers.
- Detached jobs unset `HC_SCOPE` so Herdr's 30-second exec timeout does not kill slow git fetches.
- Never call `setShared` or `cx.notify()` synchronously inside `render()`; defer via `later(cx, ...)`.
- QuickJS rejects unparenthesized mixing of `??` with `||` or `&&`.

## Done when

- `herdr-app check ~/.config/herdr-app/mods/patchbay` passes with exit code 0 and `herdr-app status` shows no mod or layout errors.
- Existing sidebar, tabs, theme, and key bindings remain unchanged; only `patchbay-toggle` and `patchbay-panel` were added.
- Clicking **Patchbay** opens and closes the 400px panel and preserves state across space switches.
- Overview, Library (Skills global + project, Agents, Rules, Servers), Clients, and Teams load live data from `patchbay`.
- Install previews available items and audit warnings before installing; Teams shows the pending diff and commit before accepting.
