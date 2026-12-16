#!/usr/bin/env bash
# Slice 3 drive: Welcome window off-screen and Take the Tour overlay in light and dark.
appearance="${1:?light or dark}"
cat <<EOF
expect-ui-offscreen;
run-command app.welcome;
wait 0.4;
expect-ui-offscreen;
ui-welcome-shot build/shots/welcome-$appearance.png;
run-command app.tour;
wait 0.3;
shot build/shots/tour-$appearance.png
EOF