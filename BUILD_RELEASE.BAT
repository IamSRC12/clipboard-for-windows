@echo off
setlocal
cd /d "%~dp0"

echo [1/3] Installing npm dependencies...
call npm install
if errorlevel 1 (
    echo ERROR: npm install failed.
    exit /b 1
)

echo.
echo [2/3] Building frontend...
call npm run build
if errorlevel 1 (
    echo ERROR: Frontend build failed.
    exit /b 1
)

echo.
echo [3/3] Building Rust release binary...
call cargo build --release --manifest-path "src-tauri\Cargo.toml" --features tauri/custom-protocol
if errorlevel 1 (
    echo ERROR: Cargo release build failed.
    exit /b 1
)

echo.
echo Build succeeded!
echo Executable: %~dp0src-tauri\target\release\clipboard-for-windows.exe
exit /b 0
