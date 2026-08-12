# Copy the embedding model into resources/ so `tauri build` bundles it (Windows).
# Run in PowerShell from the project root:  .\scripts\prepare-bundle.ps1
$ErrorActionPreference = "Stop"

$AppId = "com.personaldatalayer.desktop"
# Tauri app_data_dir on Windows = %APPDATA%\<bundle id>  (Roaming)
$Src = Join-Path $env:APPDATA "$AppId\models"
$DestDir = Join-Path $PSScriptRoot "..\src-tauri\resources\models"

Write-Host "Chuan bi goi model embedding vao app..."

if (-not (Test-Path $Src) -or -not (Get-ChildItem $Src -ErrorAction SilentlyContinue)) {
    Write-Host "Chua thay model da tai o:"
    Write-Host "  $Src"
    Write-Host ""
    Write-Host "Hay mo app mot lan va index thu mot tai lieu (de app tu tai model),"
    Write-Host "roi chay lai script nay."
    exit 1
}

if (Test-Path $DestDir) { Remove-Item $DestDir -Recurse -Force }
New-Item -ItemType Directory -Path $DestDir -Force | Out-Null
Copy-Item -Path (Join-Path $Src "*") -Destination $DestDir -Recurse -Force

$size = (Get-ChildItem $DestDir -Recurse | Measure-Object -Property Length -Sum).Sum / 1MB
Write-Host ("Da copy model vao: {0} ({1:N0} MB)" -f $DestDir, $size)
Write-Host "Gio chay: npm run tauri build  -> model se nam san trong installer (.exe)"
