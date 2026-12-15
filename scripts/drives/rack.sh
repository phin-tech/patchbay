#!/usr/bin/env bash
# Slice 3 drive: Full-bleed PatchBayView, catenary studio cables, server & skill cable patching in light and dark.
appearance="${1:?light or dark}"
cat <<EOF
expect-ui-offscreen;
place patch-bay;
expect-place patch-bay;
rack-toggle-server codex github;
rack-toggle-server codex fetch;
expect-rack-cable codex github yes;
shot build/shots/rack-$appearance.png;
rack-toggle-server codex github;
expect-rack-cable codex github no;
rack-toggle-skill claude-code code-review;
expect-rack-cable claude-code code-review no;
rack-toggle-skill claude-code code-review;
expect-rack-cable claude-code code-review yes
EOF