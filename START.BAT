@echo off
setlocal
cd /d "%~dp0"

set "RELEASE_EXE=%~dp0src-tauri\target\release\clipboard-for-windows.exe"

if exist "%RELEASE_EXE%" (
    echo Starting Clipboard for Windows...
    start "" "%RELEASE_EXE%" --show
    exit /b 0
)

echo Release executable not found at:
echo   %RELEASE_EXE%
echo.
echo Launching in development mode via Tauri...
echo (Run BUILD_RELEASE.BAT first to build the standalone release executable.)
echo.
call npx tauri dev
exit /b %ERRORLEVEL%
