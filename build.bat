@echo off
setlocal EnableExtensions
cd /d "%~dp0"
title EmberFish 0.5.4 Builder

:menu
cls
echo.
echo  ====================================================
echo                 EMBERFISH 0.5.4 BUILD MENU
echo  ====================================================
echo.
echo  [1] Legacy engine only  - UCI, no GUI, classical eval
echo  [2] Modern engine only  - UCI + model.bin evaluation
echo  [3] Desktop GUI         - Chessboard + move review
echo  [4] Modern + PGN learn  - Modern engine and the PGN importer
echo.
echo  Choose a build target:
choice /c 1234 /n
if errorlevel 4 goto build_modern_learn
if errorlevel 3 goto build_gui
if errorlevel 2 goto build_modern
if errorlevel 1 goto build_legacy
goto menu

:check_cargo
where cargo >nul 2>&1
if errorlevel 1 (
    echo.
    echo ERROR: Cargo was not found on PATH.
    echo Install Rust stable from https://rustup.rs/ and reopen this window.
    set "BUILD_EXIT=9009"
    goto finish
)
exit /b 0

:build_legacy
call :check_cargo
if errorlevel 1 goto finish
echo.
echo [1/1] Building LEGACY UCI engine...
cargo build --release --no-default-features --bin emberfish-uci
if errorlevel 1 goto build_failed
echo.
echo BUILD SUCCESSFUL
echo Executable: %CD%\target\release\emberfish-uci.exe
echo Description: UCI engine, classical evaluator, no GUI and no model file.
set "BUILD_EXIT=0"
goto finish

:build_modern
call :check_cargo
if errorlevel 1 goto finish
echo.
echo [1/2] Building MODERN UCI engine with model support...
cargo build --release --no-default-features --features modern --bin emberfish-modern
if errorlevel 1 goto build_failed
echo [2/2] Copying model.bin beside the executable...
copy /Y "model.bin" "target\release\model.bin" >nul
if errorlevel 1 goto model_copy_failed
echo.
echo BUILD SUCCESSFUL
echo Executable: %CD%\target\release\emberfish-modern.exe
echo Model:      %CD%\target\release\model.bin
echo Description: UCI engine using EmberFish's EFNNUE01 model format.
set "BUILD_EXIT=0"
goto finish

:build_modern_learn
call :check_cargo
if errorlevel 1 goto finish
echo.
echo [1/2] Building MODERN UCI engine and PGN learning importer...
cargo build --release --no-default-features --features modern --bin emberfish-modern --bin emberfish-learn
if errorlevel 1 goto build_failed
echo [2/2] Copying model.bin beside the executables...
copy /Y "model.bin" "target\release\model.bin" >nul
if errorlevel 1 goto model_copy_failed
echo.
echo BUILD SUCCESSFUL
echo Engine:   %CD%\target\release\emberfish-modern.exe
echo Model:    %CD%\target\release\model.bin
echo Importer: %CD%\target\release\emberfish-learn.exe
echo Description: Modern UCI engine plus the PGN importer. Run the importer from the project folder to turn games in pgns\ into training data.
set "BUILD_EXIT=0"
goto finish

:build_gui
call :check_cargo
if errorlevel 1 goto finish
where powershell >nul 2>&1
if errorlevel 1 (
    echo ERROR: Windows PowerShell was not found; cannot download the PNG pieces.
    set "BUILD_EXIT=1"
    goto finish
)
echo.
echo [1/3] Downloading optional Chess.com Neo PNG pieces...
powershell -NoProfile -ExecutionPolicy Bypass -File "%CD%\scripts\download_chesscom_pieces.ps1"
if errorlevel 1 echo WARNING: PNG download failed; the GUI will use fallback piece glyphs.
echo.
echo [2/3] Building EmberFish Desktop GUI...
cargo build --release --no-default-features --features gui --bin emberfish
if errorlevel 1 goto build_failed
echo [3/3] Copying PNG pieces beside the GUI executable...
if not exist "target\release\assets\pieces" mkdir "target\release\assets\pieces"
copy /Y "assets\pieces\*.png" "target\release\assets\pieces\" >nul 2>&1
echo.
echo BUILD SUCCESSFUL
echo Executable: %CD%\target\release\emberfish.exe
echo Includes: board UI, engine opponent, Chess.com-style move-quality labels.
set "BUILD_EXIT=0"
goto finish

:build_failed
set "BUILD_EXIT=%ERRORLEVEL%"
echo.
echo BUILD FAILED. Cargo's compiler output is shown above.
echo Copy that output if you want help fixing it.
goto finish

:model_copy_failed
echo ERROR: model.bin could not be copied. Check that model.bin exists in the project folder.
set "BUILD_EXIT=1"
goto finish

:finish
echo.
echo Press any key to close this window...
pause >nul
exit /b %BUILD_EXIT%
