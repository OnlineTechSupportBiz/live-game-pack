@echo off
start "" "%~dp0live-game-pack.exe" --bots
timeout /t 2 /nobreak >nul
call "%~dp0go-live.bat"
