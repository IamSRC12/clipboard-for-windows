@echo off
setlocal
cd /d "%~dp0.."

set "FORCE_DEV=0"
if /i "%~1"=="--dev" set "FORCE_DEV=1"

:: Refresh CODE.TXT snapshot for instant review
if exist "scripts\export_code_txt.ps1" (
    powershell -NoProfile -ExecutionPolicy Bypass -File "scripts\export_code_txt.ps1" >nul 2>&1
)

set "RELEASE_EXE=%~dp0..\src-tauri\target\release\clipboard-for-windows.exe"

if "%FORCE_DEV%"=="0" if exist "%RELEASE_EXE%" (
    echo Starting Clipboard for Windows...
    start "" "%RELEASE_EXE%" --show
    exit /b 0
)

where cargo >nul 2>&1
if errorlevel 1 (
    echo ERROR: Rust ^(cargo^) not found in PATH. Install from https://rustup.rs/
    pause
    exit /b 1
)

where npm >nul 2>&1
if errorlevel 1 (
    echo ERROR: Node.js / npm not found in PATH. Install Node.js 18+.
    pause
    exit /b 1
)

if not exist "node_modules" (
    echo Installing npm dependencies...
    call npm install
    if errorlevel 1 exit /b 1
)

echo Launching Clipboard for Windows in dev hot-reload mode...
echo ^(Run scripts\BUILD_RELEASE.BAT to build the standalone .exe^)
call npm run tauri dev
exit /b %ERRORLEVEL%
