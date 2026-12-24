LIVE GAME PACK - LINUX
========================

Four games in one window for TikTok LIVE: Crossword, Word Finder, Territory Wars and
Ring Royale. After every 2 rounds chat votes (A, B, C or D) for the next game.

QUICK START
  1. Make sure ./live-game-pack is executable (chmod +x live-game-pack *.sh).
  2. ./demo.sh               - try it with a fake crowd, no TikTok needed.
     ./demo-ring-royale.sh   - the same demo, starting on Ring Royale.
     ./live-game-pack        - open an empty lobby.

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
  B (Word Finder), C (Territory Wars) or D (Ring Royale). One vote per viewer; a new
  vote replaces the old one. The winning game starts with a fresh board and a fresh
  leaderboard. Ring Royale carries on with the next match of its tournament.

RING ROYALE
  Viewers type RED or BLUE once to pick a corner. After that every comment is a cheer.
  They can also call moves: DROPKICK, SLAP, SLAM, FINISHER, HEAL, BLOCK, REVERSE, SAVE.
  Settings are under "ring" in config.json. The league is saved in data/ring-royale.json.
  If option D is ever missing from the vote, the graphics card refused Ring Royale and the
  reason is in data/ring-royale.error.txt.

Copyright 2026 Online Tech Support LLC.
