# Build a Windows installer (.exe / NSIS) for BIZZTALK. Run in PowerShell from the
# project root:  .\scripts\build-windows.ps1
# Requirements: Node.js, Rust (rustup, MSVC toolchain), Visual Studio Build Tools
# (C++), WebView2 runtime (preinstalled on Win10/11).
#   .\scripts\build-windows.ps1         -> ban Full (co AI, goi san model)
#   .\scripts\build-windows.ps1 -Lite   -> ban Lite (chi Don dep & Sap xep, khong AI)
param([switch]$Lite)
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

if ($Lite) {
    Write-Host "==> 1/4  Ban Lite: bo qua model embedding."
} else {
    Write-Host "==> 1/4  Copy model embedding vao app (bat buoc)..."
    & (Join-Path $PSScriptRoot "prepare-bundle.ps1")
}

Write-Host "==> 2/4  Cai phu thuoc frontend..."
npm install

Write-Host "==> 3/4  Build ban phat hanh (.exe/NSIS)... (mat vai phut)"
if ($Lite) {
    npm run tauri:build:lite
} else {
    npm run tauri build
}

Write-Host "==> 4/4  Xong. Tim file cai o:"
$nsis = "src-tauri\target\release\bundle\nsis"
if (Test-Path $nsis) {
    Get-ChildItem "$nsis\*.exe" | ForEach-Object { Write-Host "  $($_.FullName)" }
} else {
    Write-Host "  Khong thay thu muc nsis - kiem lai log build phia tren."
    exit 1
}
Write-Host ""
Write-Host "Gui kem file HUONG-DAN-CAI-DAT-WINDOWS.md cho nguoi nhan."
