@echo off
setlocal

echo Re-enabling Microsoft Clipboard History...
reg add "HKCU\Software\Microsoft\Clipboard" /v EnableClipboardHistory /t REG_DWORD /d 1 /f
if errorlevel 1 (
    echo ERROR: Failed to update registry key HKCU\Software\Microsoft\Clipboard.
    exit /b 1
)

echo.
echo Microsoft Clipboard History has been re-enabled.
echo If "Clipboard for Windows" is currently running, close it from the system tray
echo (right-click tray icon ^> Quit) so Win+V returns to the Windows default overlay.
exit /b 0
