Live Game Pack - Windows 10 / 11
================================

Portable folder, no installer:

  live-game-pack.exe      the game (double-click live-game-pack.bat)
  live-game-pack.bat      starts the empty lobby (for real TikTok chat)
  demo.bat                starts the demo (fake crowd, watch all 3 games + voting)
  go-live.bat             asks for your TikTok handle, installs the Node connector once, starts game + bridge
  bridge\                 Node TikTok connector
  README-WINDOWS.txt      this file

From a source checkout (this repo on GitHub): install Rust and Node.js, then run
  scripts\go-live.bat
It looks for the game in target\release or dist and builds it first if needed.

Twitch: double-click go-live-twitch.bat and enter your channel name (no login needed).

Voting: every 2 rounds of the current game a box appears - viewers type A (Crossword), B (Word Finder)
or C (Territory Wars) in chat; each viewer counts once; after 20 seconds the winner starts.

Build from source (PowerShell, needs Rust):
  powershell -ExecutionPolicy Bypass -File .\scripts\build-windows.ps1
  powershell -ExecutionPolicy Bypass -File .\scripts\build-windows.ps1 -Package
Output: dist\live-game-pack-windows-x64\

OBS: Window Capture the game window, or Display Capture on a 576x1024 vertical monitor.
The stage is always 9:16 and the window snaps itself to 9:16 so there are no side gutters.

Command line:
  live-game-pack.exe --demo (fake crowd), --port 4135 (API, default), --size WxH (default 576x1024)

Copyright 2026 Online Tech Support LLC.
