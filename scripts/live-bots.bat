@echo off
REM Copyright 2026 Online Tech Support LLC
setlocal
set "HERE=%~dp0"
set "EXE=%HERE%live-game-pack.exe"
if not exist "%EXE%" set "EXE=%HERE%..\target\release\live-game-pack.exe"
if not exist "%EXE%" set "EXE=%HERE%..\dist\live-game-pack-windows-x64\live-game-pack.exe"
if not exist "%EXE%" (
  echo live-game-pack.exe was not found. Build it first with scripts\build-windows.ps1
  pause
  exit /b 1
)
start "" "%EXE%" --bots
timeout /t 2 /nobreak >nul
call "%HERE%go-live.bat"
