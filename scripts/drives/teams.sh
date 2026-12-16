#!/usr/bin/env bash
# Slice 1 drive: Pending team update banner, unified TOML diff review, and accepting changes in light and dark.
appearance="${1:?light or dark}"
cat <<EOF
expect-ui-offscreen;
place servers;
expect-pending-teams 1;
team-review phin-tech;
shot build/shots/team-diff-$appearance.png;
team-accept;
expect-pending-teams 0;
server-select notion;
expect-server-state notion offered;
shot build/shots/servers-team-accepted-$appearance.png
EOF