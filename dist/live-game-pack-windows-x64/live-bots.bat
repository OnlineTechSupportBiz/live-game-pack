@echo off
REM Copyright 2026 Online Tech Support LLC
start "" "%~dp0live-game-pack.exe" --bots
timeout /t 2 /nobreak >nul
call "%~dp0go-live.bat"
