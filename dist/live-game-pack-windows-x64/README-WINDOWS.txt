Live Game Pack - Windows 10 / 11
================================

Portable folder, no installer:

  live-game-pack.exe      the game (double-click live-game-pack.bat)
  live-game-pack.bat      starts the empty lobby (for real TikTok chat)
  demo.bat                starts the demo (fake crowd, watch all 4 games + voting)
  demo-ring-royale.bat    the same demo, starting on Ring Royale
  go-live.bat             asks for your TikTok handle, installs the Node connector once, starts game + bridge
  bridge\                 Node TikTok connector
  README-WINDOWS.txt      this file

From a source checkout (this repo on GitHub): install Rust and Node.js, then run
  scripts\go-live.bat
It looks for the game in target\release or dist and builds it first if needed.

Twitch: double-click go-live-twitch.bat and enter your channel name (no login needed).

Voting: every 2 rounds of the current game a box appears - viewers type A (Crossword), B (Word Finder),
C (Territory Wars) or D (Ring Royale) in chat; each viewer counts once; after 20 seconds the winner starts.

Ring Royale: viewers type RED or BLUE once to pick a corner. After that every comment is a cheer. They can
also call moves: DROPKICK, SLAP, SLAM, FINISHER, HEAL, BLOCK, REVERSE, SAVE. Settings are under "ring" in
config.json. The league is saved in data\ring-royale.json next to the game. If option D is ever missing from
the vote, the graphics card refused Ring Royale and the reason is in data\ring-royale.error.txt.

Build from source (PowerShell, needs Rust):
  powershell -ExecutionPolicy Bypass -File .\scripts\build-windows.ps1
  powershell -ExecutionPolicy Bypass -File .\scripts\build-windows.ps1 -Package
Output: dist\live-game-pack-windows-x64\

OBS: Window Capture the game window, or Display Capture on a 576x1024 vertical monitor.
The stage is always 9:16 and the window snaps itself to 9:16 so there are no side gutters.

Command line:
  live-game-pack.exe --demo (fake crowd), --port 4135 (API, default), --size WxH (default 576x1024)

Copyright 2026 Online Tech Support LLC.
