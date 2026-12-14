@echo off
rem Clears the Mark-of-the-Web on the binaries, then starts the app.
powershell -NoProfile -Command "Get-ChildItem '%~dp0*.exe' | Unblock-File"
start "" "%~dp0own-app.exe"
