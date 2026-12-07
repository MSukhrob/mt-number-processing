@echo off
rem Builds the app on Windows and puts the program in the "dist" folder.
rem Double-click this file, or run "build.bat run" to start the app after building.
setlocal
cd /d "%~dp0"

where cargo >nul 2>nul
if errorlevel 1 (
    echo Rust is not installed.
    echo 1. Install "Desktop development with C++" from Visual Studio Build Tools.
    echo 2. Install Rust from https://rustup.rs
    echo Then run this file again.
    pause
    exit /b 1
)

echo Building Multi-threaded Number Processing. The first build takes a few minutes...
cargo build --release
if errorlevel 1 (
    echo.
    echo The build failed. Read the error above.
    pause
    exit /b 1
)

if not exist dist mkdir dist
copy /y "target\release\mt-number-processing.exe" "dist\mt-number-processing.exe" >nul
echo.
echo Done. The program is dist\mt-number-processing.exe

if /i "%~1"=="run" (
    start "" "dist\mt-number-processing.exe"
) else (
    pause
)
