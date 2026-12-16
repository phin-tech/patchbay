#!/usr/bin/env bash
# Draws the pictures for Patchbay's page on apps.phin.tech into docs/media using the hidden off-screen Driver.
set -euo pipefail
cd "$(dirname "$0")/.."

mkdir -p docs/media

PATCHBAY_NO_BUILD=1 scripts/drive light "place servers; server-select github; shot docs/media/servers.png; server-add-sheet catalog; sheet-shot docs/media/add-server.png; close-sheet; place clients; client-select codex; client-connect codex; shot docs/media/clients.png; toast-clear; place skills; lib-select skill deploy-helper; shot docs/media/skills.png" >/dev/null
PATCHBAY_NO_BUILD=1 scripts/drive dark "place servers; server-select github; shot docs/media/servers-dark.png" >/dev/null

for img in docs/media/servers.png docs/media/add-server.png docs/media/clients.png docs/media/skills.png docs/media/servers-dark.png; do
    echo "$img"
done
