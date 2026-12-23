#!/bin/sh
# Copyright 2026 Online Tech Support LLC
cd "$(dirname "$0")"
./live-game-pack --bots &
GAME=$!
sleep 2
./go-live.sh
wait "$GAME"
