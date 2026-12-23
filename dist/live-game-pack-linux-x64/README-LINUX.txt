LIVE GAME PACK - LINUX
========================

Three games in one window for TikTok LIVE: Crossword, Word Finder and Territory Wars.
After every 2 rounds chat votes (A, B or C) for the next game.

QUICK START
  1. Make sure ./live-game-pack is executable (chmod +x live-game-pack *.sh).
  2. ./demo.sh          - try it with a fake crowd, no TikTok needed.
     ./live-game-pack   - open an empty lobby.

GO LIVE WITH TIKTOK CHAT
  1. Install Node.js 20 or newer.
  2. Run ./go-live.sh, enter your TikTok username (without the @).
     The game starts and the chat connector connects.

TWITCH
  ./go-live-twitch.sh  - enter your Twitch channel name; no login or API key needed.

OPTIONS
  --demo            fake crowd that plays and votes
  --bots            demo bots only (same lobby as real chat)
  --port 4135       local API port (default 4135)
  --size 576x1024   window size (default)
  --fast            shorter rounds for testing

CAPTURE IN OBS
  Add a Window Capture for "Live Game Pack". The stage is 9:16 out of the box.

FILES
  config.json       optional overrides (defaults are built into the binary)
  bridge/           TikTok chat connector (Node.js)
  LICENSE           MIT

VOTING
  After 2 rounds of the current game a box appears. Viewers type A (Crossword),
  B (Word Finder) or C (Territory Wars). One vote per viewer; a new vote replaces
  the old one. The winning game starts with a fresh board and a fresh leaderboard.

Copyright 2026 Online Tech Support LLC.
