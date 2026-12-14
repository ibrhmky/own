@echo off
rem Launch own minimized, without stealing focus.
set OWN_MINIMIZED=1
start "" /min "%~dp0target\release\own-app.exe"
