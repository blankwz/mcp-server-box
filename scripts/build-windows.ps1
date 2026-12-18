$ErrorActionPreference = "Stop"

# Read version from Cargo.toml
$cargoToml = Get-Content -Raw Cargo.toml
if ($cargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
    $version = $Matches[1]
} else {
    throw "Failed to parse version from Cargo.toml"
}

Write-Host "Building mcp-server-box v$version for Windows x86_64 MSVC..." -ForegroundColor Cyan

# Build embedded Web UI
Push-Location web
npm ci
npm run build
Pop-Location

# Build standalone Windows x86_64 MSVC executable
rustup target add x86_64-pc-windows-msvc
cargo build --release --target x86_64-pc-windows-msvc

$releaseDir = "target\x86_64-pc-windows-msvc\release"
$rawExe = Join-Path $releaseDir "mcp-server-box.exe"
$versionedExe = Join-Path $releaseDir "mcp-server-box-v$version-windows-x64.exe"
Copy-Item -Force $rawExe $versionedExe

Get-Item $rawExe, $versionedExe | Format-List Name, Length, LastWriteTime, FullName
