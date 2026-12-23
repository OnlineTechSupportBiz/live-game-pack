#!/bin/sh
# Copyright 2026 Online Tech Support LLC
cd "$(dirname "$0")"
./live-game-pack --bots >/dev/null 2>&1 &
sleep 2
exec ./go-live.sh
