@echo off
setlocal
cd /d "%~dp0.."

echo [1/4] Installing npm dependencies...
call npm install
if errorlevel 1 (
    echo ERROR: npm install failed.
    exit /b 1
)

echo.
echo [2/4] Building frontend...
call npm run build
if errorlevel 1 (
    echo ERROR: Frontend build failed.
    exit /b 1
)

echo.
echo [3/4] Building Rust release binary...
call cargo build --release --manifest-path "src-tauri\Cargo.toml" --features tauri/custom-protocol
if errorlevel 1 (
    echo ERROR: Cargo release build failed.
    exit /b 1
)

echo.
echo [4/4] Refreshing CODE.TXT...
if exist "scripts\export_code_txt.ps1" (
    powershell -NoProfile -ExecutionPolicy Bypass -File "scripts\export_code_txt.ps1"
)

echo.
echo Build succeeded!
echo Executable: %~dp0..\src-tauri\target\release\clipboard-for-windows.exe
exit /b 0
