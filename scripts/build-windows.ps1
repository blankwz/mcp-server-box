$ErrorActionPreference = "Stop"

# Build embedded Web UI
Push-Location web
npm ci
npm run build
Pop-Location

# Build standalone Windows x86_64 MSVC executable
rustup target add x86_64-pc-windows-msvc
cargo build --release --target x86_64-pc-windows-msvc

Get-Item target\x86_64-pc-windows-msvc\release\mcp-server-box.exe | Format-List Name, Length, FullName
