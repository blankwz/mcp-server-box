@echo off
setlocal enabledelayedexpansion

set "ROOT_DIR=%~dp0.."
set "REL_DIR=%ROOT_DIR%\target\release"
set "TRIPLE_REL_DIR=%ROOT_DIR%\target\x86_64-pc-windows-msvc\release"
set "EXE_PATH="

rem 1. Prefer newest versioned release binary in repo root (mcp-server-box-v*-windows-x64.exe)
for /f "delims=" %%F in ('dir /b /o-d "%ROOT_DIR%\mcp-server-box-v*-windows-x64.exe" 2^>nul') do (
    if not defined EXE_PATH set "EXE_PATH=%ROOT_DIR%\%%F"
)

rem 2. Fallback to default `cargo build --release` output
if not defined EXE_PATH (
    if exist "%REL_DIR%\mcp-server-box.exe" (
        set "EXE_PATH=%REL_DIR%\mcp-server-box.exe"
    )
)

rem 3. Fallback to explicit target-triple release directory
if not defined EXE_PATH (
    for /f "delims=" %%F in ('dir /b /o-d "%TRIPLE_REL_DIR%\mcp-server-box-v*-windows-x64.exe" 2^>nul') do (
        if not defined EXE_PATH set "EXE_PATH=%TRIPLE_REL_DIR%\%%F"
    )
)
if not defined EXE_PATH (
    if exist "%TRIPLE_REL_DIR%\mcp-server-box.exe" (
        set "EXE_PATH=%TRIPLE_REL_DIR%\mcp-server-box.exe"
    )
)

if not defined EXE_PATH (
    echo [ERROR] No release executable found in repo root or target\release.
    echo Please build first: cargo build --release
    pause
    exit /b 1
)

echo Launching isolated Dev/Test mode:
echo   "%EXE_PATH%" dev %*
start "" "%EXE_PATH%" dev %*
