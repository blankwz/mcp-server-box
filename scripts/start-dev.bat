@echo off
setlocal enabledelayedexpansion

set "REL_DIR=%~dp0..\target\x86_64-pc-windows-msvc\release"
set "EXE_PATH="

for /f "delims=" %%F in ('dir /b /o-d "%REL_DIR%\mcp-server-box-v*-windows-x64.exe" 2^>nul') do (
    if not defined EXE_PATH set "EXE_PATH=%REL_DIR%\%%F"
)

if not defined EXE_PATH (
    if exist "%REL_DIR%\mcp-server-box.exe" (
        set "EXE_PATH=%REL_DIR%\mcp-server-box.exe"
    )
)

if not defined EXE_PATH (
    echo [ERROR] No release executable found in "%REL_DIR%".
    echo Please build first: cargo build --release --target x86_64-pc-windows-msvc
    pause
    exit /b 1
)

echo Launching isolated Dev/Test mode:
echo   "%EXE_PATH%" dev %*
start "" "%EXE_PATH%" dev %*
