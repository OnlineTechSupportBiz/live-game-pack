@echo off
REM Copyright 2026 Online Tech Support LLC
REM Starts Live Game Pack and connects Twitch chat (public chat, no login needed).
setlocal
set "HERE=%~dp0"
set "BRIDGE=%HERE%bridge"
if not exist "%BRIDGE%\twitch-bridge.mjs" set "BRIDGE=%HERE%..\bridge"
if not exist "%BRIDGE%\twitch-bridge.mjs" (
  echo Could not find the bridge folder next to this script.
  pause
  exit /b 1
)
set "EXE="
if exist "%HERE%live-game-pack.exe" set "EXE=%HERE%live-game-pack.exe"
if exist "%HERE%..\Cargo.toml" (
  where cargo >nul 2>nul
  if not errorlevel 1 (
    echo Building the latest code ^(first time takes a couple of minutes^)...
    pushd "%HERE%.."
    cargo build --release
    popd
  )
)
if not defined EXE if exist "%HERE%..\target\release\live-game-pack.exe" set "EXE=%HERE%..\target\release\live-game-pack.exe"
if not defined EXE if exist "%HERE%..\dist\live-game-pack-windows-x64\live-game-pack.exe" set "EXE=%HERE%..\dist\live-game-pack-windows-x64\live-game-pack.exe"
if defined EXE (
  echo Starting Live Game Pack...
  start "" "%EXE%"
) else (
  echo The game is not built yet. Install Rust from https://rustup.rs and run scripts\build-windows.ps1
  pause
  exit /b 1
)
where node >nul 2>nul
if errorlevel 1 (
  echo Node.js is not installed. Install the LTS version from https://nodejs.org and run this again.
  pause
  exit /b 1
)
set /p CHANNEL=Enter your Twitch channel name (without #): 
if "%CHANNEL%"=="" exit /b 1
cd /d "%BRIDGE%"
node twitch-bridge.mjs --channel "%CHANNEL%"
pause
