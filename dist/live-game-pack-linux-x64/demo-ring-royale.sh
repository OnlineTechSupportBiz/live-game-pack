#!/bin/sh
# The demo, starting on Ring Royale
cd "$(dirname "$0")"
PACK_START_MODE=3 exec ./live-game-pack --demo "$@"
