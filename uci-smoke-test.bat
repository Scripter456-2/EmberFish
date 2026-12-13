@echo off
setlocal
cd /d "%~dp0"
if not exist "target\release\emberfish-uci.exe" (
  echo Build first by running build.bat
  pause
  exit /b 1
)
(
  echo uci
  echo isready
  echo position startpos
  echo go depth 4
  echo quit
) | "target\release\emberfish-uci.exe"
