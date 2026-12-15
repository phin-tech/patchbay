#!/usr/bin/env bash
# Slice 1 drive: Servers list & detail (Key required banner, native Tools Table, filter qualifiers,
# saving a secret in memory, toggling a tool, and Add Server Catalog + Paste sheets) in light and dark.
appearance="${1:?light or dark}"
cat <<EOF
expect-ui-offscreen;
place servers;
expect-place servers;
commands;
shortcuts;
server-select github;
expect-server-state github needs-secret;
shot build/shots/servers-key-required-$appearance.png;
server-select fetch;
expect-server-state fetch running;
expect-tool-exposed fetch clear_cache off;
shot build/shots/servers-tools-$appearance.png;
server-toggle-tool fetch clear_cache on;
expect-tool-exposed fetch clear_cache on;
filter is:waiting;
wait 0.25;
expect-server-count 2;
filter clear;
wait 0.25;
server-add-sheet catalog;
expect-sheet shown;
sheet-shot build/shots/add-server-catalog-$appearance.png;
close-sheet;
expect-sheet none;
server-add-sheet paste;
expect-sheet shown;
sheet-shot build/shots/add-server-paste-$appearance.png;
close-sheet;
expect-sheet none
EOF