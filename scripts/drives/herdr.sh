#!/usr/bin/env bash
# Herdr drive: Mods & Layouts master-detail, static capabilities, audit findings & review approval in light & dark.
appearance="${1:?light or dark}"
cat <<EOF
expect-ui-offscreen;
place herdr;
expect-place herdr;
commands;
shortcuts;
herdr-select mod pr-sidebar;
expect-herdr-warnings 1;
shot build/shots/herdr-mod-findings-$appearance.png;
herdr-approve;
expect-herdr-warnings 0;
shot build/shots/herdr-mod-approved-$appearance.png;
herdr-select layout desk;
shot build/shots/herdr-layout-$appearance.png
EOF
