# Your Herdr mods and layouts

Patchbay manages **Herdr mods** (`~/.config/herdr-app/mods/<name>/`) and **layouts**
(`~/.config/herdr-app/layouts/<name>.json`) from git repositories or local folders, with static security and
capability auditing, structural validation, safe `keys.json` merging, and on-demand `herdr-app check`.

## Adding mods and layouts

Choose **Add Herdr Mods or Layouts…** in the **Herdr** menu (or **Add…** in the Herdr place, ⌘7), or run from a
terminal:

```sh
patchbay mods add owner/repo --list
patchbay mods add https://herdr.dev/mods/owner/repo --name my-mod
patchbay mods add ~/src/my-mod --name my-mod --merge-keys
patchbay layouts add owner/repo --name desk
```

Patchbay discovers mods and layouts across common repository layouts: `mods/<name>/`, `mod/mods/<name>/`,
`packages/<pkg>/mods/<name>/`, `layouts/<name>.json`, and standalone mod repositories. Installing a layout
automatically installs any mods from the same source that the layout references.

## Static audit and capabilities

Before installing, on updates, and on demand (`patchbay mods audit`), Patchbay inspects every file **statically**
(without running any JavaScript):

- **Capabilities**: flags whether a mod reaches the network (`fetch`, `WebSocket`), runs external programs (`exec`,
  `hc`, `process.run`), reads or writes files (`readTextFile`, `writeTextFile`, `fs/promises`, `watchFolder`), bundles
  host scripts (`.sh`, `.ps1`, `.jxa`, `.py`, …), runs Herdr app commands, or registers a terminal link handler.
- **Security findings**: runs Patchbay's shared audit rules (compiled binaries, hidden Unicode, `curl | sh`,
  `base64 -d | sh`, credential reads/exfiltration, destructive `rm -rf`, `sudo`) plus dynamic JavaScript evaluation
  (`eval`, `new Function`) and unguarded side effects in `init()` (calling `exec`/`hc`/`writeTextFile` without
  `if (checking()) return;`).
- **Structural checks**: validates `mod.json` (`place`, `size`, `focusable`, Rust regexes in `link_handlers`, `palette`
  entries), checks that `link.js` exports `handleLink`, verifies `image("mods/...")` / `svg("mods/...")` asset paths,
  and checks that layout JSONs reference available mods.

Reviewed items can be approved for their current content hash in `~/.config/patchbay/audit-approvals.json`
(`herdr:mod:<name>` and `herdr:layout:<name>`), either from the Herdr place or via `patchbay audit approve`.

## Running `herdr-app check`

Because `herdr-app check <mod folder>` runs a mod's `init()` for real (and `exec`/`hc`/`writeTextFile` can execute
during a check), Patchbay **never** runs `herdr-app check` automatically on untrusted fetched previews. Run it on
demand against installed mods with **Run Check** in the Herdr place or:

```sh
patchbay mods verify [name…]
```

Patchbay looks for `herdr-app` in **Settings ▸ Herdr**, then `PATH`, `~/.local/bin/herdr-app`, and
`/Applications/Herdr.app/Contents/MacOS/herdr-app`.

## What Patchbay leaves alone

- **Shipped by Herdr**: mods and layouts recorded in `~/.config/herdr-app/installed.json` are read-only and never
  overwritten or removed.
- **Your own / Linked**: unmanaged folders, files, and symlinks are listed and audited, never overwritten or deleted.
- **Locally edited**: managed mods or layouts you edit after install are left untouched on update or remove.
- **`keys.json`**: merging adds only non-conflicting bindings, backs up `keys.json` to `keys.json.patchbay-backup`
  once, and never replaces a key you already use.

## From a team

A team's `patchbay.toml` can share Herdr mods and layouts under `[mods]` and `[layouts]`, using the same `sources`
and `install` keys as `[skills]`, `[agents]`, and `[instructions]`.
