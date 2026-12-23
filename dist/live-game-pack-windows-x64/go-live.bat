@echo off
REM Copyright 2026 Online Tech Support LLC
REM Works both from the packaged folder (live-game-pack.exe + bridge\ beside this file)
REM and straight from a source checkout (run scripts\go-live.bat; it builds the game if needed).
setlocal
set "HERE=%~dp0"

rem --- find the bridge folder ---
set "BRIDGE=%HERE%bridge"
if not exist "%BRIDGE%\tiktok-bridge.mjs" set "BRIDGE=%HERE%..\bridge"
if not exist "%BRIDGE%\tiktok-bridge.mjs" (
  echo Could not find the bridge folder next to this script ^(looking for bridge\tiktok-bridge.mjs^).
  pause
  exit /b 1
)

rem --- find (or build) the game ---
set "EXE="
if exist "%HERE%live-game-pack.exe" set "EXE=%HERE%live-game-pack.exe"
if not defined EXE if exist "%HERE%..\target\release\live-game-pack.exe" set "EXE=%HERE%..\target\release\live-game-pack.exe"
if not defined EXE if exist "%HERE%..\dist\live-game-pack-windows-x64\live-game-pack.exe" set "EXE=%HERE%..\dist\live-game-pack-windows-x64\live-game-pack.exe"
rem Source checkout: always build so the exe matches the current code.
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
if defined EXE (
  echo Starting Live Game Pack...
  start "" "%EXE%"
) else (
  echo The game is not built yet.
  echo Install Rust from https://rustup.rs, then run: powershell -ExecutionPolicy Bypass -File .\scripts\build-windows.ps1
  echo Or use the packaged release folder that already contains live-game-pack.exe.
  pause
  exit /b 1
)

rem --- start the TikTok connector ---
where node >nul 2>nul
if errorlevel 1 (
  echo Node.js is not installed. Install the LTS version from https://nodejs.org and run this again.
  pause
  exit /b 1
)
set /p HANDLE=Enter your TikTok username (without @): 
if "%HANDLE%"=="" exit /b 1
pushd "%BRIDGE%"
if not exist node_modules (
  echo First time setup: installing the TikTok connector...
  call npm install
  if errorlevel 1 (
    echo npm install failed. Check your internet connection and try again.
    popd
    pause
    exit /b 1
  )
)
node tiktok-bridge.mjs --user "%HANDLE%"
popd
pause
