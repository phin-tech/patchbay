#!/usr/bin/env bash
# Slice 2 drive: Clients place (Installed vs collapsed Not Found, Connect, 3-segment Layout, Take Over) in light & dark.
appearance="${1:?light or dark}"
cat <<EOF
expect-ui-offscreen;
place clients;
expect-place clients;
commands;
shortcuts;
client-select codex;
expect-client-connected codex no;
expect-client-unmanaged codex 1;
shot build/shots/clients-before-$appearance.png;
client-connect codex;
expect-client-connected codex yes;
client-layout codex per-server;
client-take-over codex;
expect-client-unmanaged codex 0;
shot build/shots/clients-connected-$appearance.png
EOF