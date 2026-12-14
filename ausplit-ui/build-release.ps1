# Ausplit - Copyright (c) 2026 Panth Patel
# SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
# https://github.com/panthpatel12/Ausplit
# ausplit-canary: ausplit-tdvn3xucarwr

$ErrorActionPreference = "Stop"

$uiDir = $PSScriptRoot
$backendDir = Split-Path -Parent $uiDir

Write-Host "=== 1/4 Running backend tests ===" -ForegroundColor Cyan
Push-Location $backendDir
try {
    cargo test
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} finally {
    Pop-Location
}

Write-Host "=== 2/4 Running desktop tests ===" -ForegroundColor Cyan
Push-Location $uiDir
try {
    cargo test
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    Write-Host "=== 3/4 Building release Ausplit.exe ===" -ForegroundColor Cyan
    cargo build --release
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $distDir = Join-Path $uiDir "dist"
    New-Item -ItemType Directory -Force -Path $distDir | Out-Null
    $srcExe = Join-Path $uiDir "target\release\Ausplit.exe"
    $dstExe = Join-Path $distDir "Ausplit.exe"
    Copy-Item -Path $srcExe -Destination $dstExe -Force

    Write-Host "=== 4/4 Release artifact ===" -ForegroundColor Cyan
    $item = Get-Item $dstExe
    Write-Host ("Path: {0}" -f $item.FullName)
    Write-Host ("Size: {0:N0} bytes ({1:N2} MB)" -f $item.Length, ($item.Length / 1MB))
    $item.VersionInfo | Format-List *
} finally {
    Pop-Location
}
