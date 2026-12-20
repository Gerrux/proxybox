@echo off
setlocal
cd /d "%~dp0src-gpui" || exit /b 1
if exist "target\release\pg-desktop.exe" (
  start "" "target\release\pg-desktop.exe" --demo %*
  exit /b 0
)
call "..\run-gpui.bat" --demo %*
exit /b %errorlevel%
