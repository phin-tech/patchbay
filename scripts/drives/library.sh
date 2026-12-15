#!/usr/bin/env bash
# Slice 2 drive: Library places (Skills, Agents, Instructions) with deduplicated Findings & review approval in light & dark.
appearance="${1:?light or dark}"
cat <<EOF
expect-ui-offscreen;
place skills;
expect-place skills;
commands;
shortcuts;
lib-select skill deploy-helper;
expect-lib-findings skill 3;
shot build/shots/library-skill-findings-$appearance.png;
lib-approve;
expect-lib-findings skill 0;
shot build/shots/library-skill-approved-$appearance.png;
place agents;
expect-place agents;
lib-select agent setup-helper;
shot build/shots/library-agent-$appearance.png;
place instructions;
expect-place instructions;
shot build/shots/library-instruction-$appearance.png
EOF