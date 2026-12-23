#!/bin/sh
# Copyright 2026 Online Tech Support LLC
cd "$(dirname "$0")"
if pgrep -x live-game-pack >/dev/null; then :; else ./live-game-pack >/dev/null 2>&1 & fi
cd bridge
if [ ! -d node_modules ]; then npm install; fi
printf "Enter your TikTok username (without @): "
read HANDLE
exec node tiktok-bridge.mjs --user "$HANDLE"
