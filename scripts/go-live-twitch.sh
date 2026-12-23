#!/bin/sh
# Copyright 2026 Online Tech Support LLC
cd "$(dirname "$0")"
if pgrep -x live-game-pack >/dev/null; then :; else ./live-game-pack >/dev/null 2>&1 & fi
printf "Enter your Twitch channel name (without #): "
read CHANNEL
exec node bridge/twitch-bridge.mjs --channel "$CHANNEL"
