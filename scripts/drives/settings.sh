#!/usr/bin/env bash
# Slice 3 drive: Native fixed-toolbar Settings window off-screen in light and dark.
appearance="${1:?light or dark}"
cat <<EOF
expect-ui-offscreen;
settings;
expect-ui-offscreen;
settings-shot build/shots/settings-$appearance.png
EOF