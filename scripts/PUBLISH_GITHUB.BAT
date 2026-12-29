@echo off
setlocal
cd /d "%~dp0.."

set "MSG=%~1"
if "%MSG%"=="" (
    set /p "MSG=Enter update summary (press Enter for auto message): "
)

powershell -NoProfile -ExecutionPolicy Bypass -File "scripts\publish_github.ps1" -Message "%MSG%" -Bump patch
if errorlevel 1 (
    echo.
    echo ERROR: GitHub publish failed. Check git login / remote settings.
    pause
    exit /b 1
)

pause
exit /b 0
