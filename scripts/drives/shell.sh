#!/usr/bin/env bash
# Slice 0 drive: window shell, unified toolbar, places, command registry, shortcut uniqueness, palette, Keys sheet,
# and off-screen window placement in light and dark.
appearance="${1:?light or dark}"
cat <<EOF
expect-ui-offscreen;
expect-gateway listening;
commands;
shortcuts;
place patch-bay;
expect-place patch-bay;
place servers;
expect-place servers;
shot build/shots/shell-$appearance.png;
palette Add Server;
expect-palette-shown yes;
expect-palette-first Add Server…;
shot build/shots/palette-$appearance.png;
palette-close;
expect-palette-shown no;
run-command app.keys;
expect-sheet shown;
sheet-shot build/shots/keys-$appearance.png;
close-sheet;
expect-sheet none
EOF
