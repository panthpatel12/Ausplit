# Ausplit - Copyright (c) 2026 Panth Patel
# SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
# https://github.com/panthpatel12/Ausplit
# ausplit-canary: ausplit-28b3b32x7qzy

param(
    [Parameter(Mandatory = $true)]
    [string]$OutDir,

    [string]$ReleaseZip = ""
)

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

Push-Location $repoRoot
try {
    $commit = (git rev-parse HEAD 2>$null)
    if (-not $commit) { $commit = "UNCOMMITTED" }
    $utcNow = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    $outFile = Join-Path $OutDir ("ausplit-provenance-{0}.txt" -f (Get-Date -Format "yyyyMMdd-HHmmss"))

    $lines = New-Object System.Collections.Generic.List[string]
    $lines.Add("Ausplit Proof of Authorship / Source Provenance")
    $lines.Add("Generated (UTC): $utcNow")
    $lines.Add("Git Commit: $commit")
    $lines.Add("")

    $tracked = git ls-files | Where-Object { $_ -match '\.(rs|slint|ps1)$|^Cargo\.toml$|^ausplit-ui/Cargo\.toml$' }
    foreach ($rel in $tracked) {
        $full = Join-Path $repoRoot $rel
        if (Test-Path $full) {
            $hash = (Get-FileHash -Path $full -Algorithm SHA256).Hash
            $lines.Add("$hash  $rel")
        }
    }

    if ($ReleaseZip -and (Test-Path $ReleaseZip)) {
        $zipHash = (Get-FileHash -Path $ReleaseZip -Algorithm SHA256).Hash
        $lines.Add("")
        $lines.Add("Release Zip SHA-256:")
        $lines.Add("$zipHash  $(Split-Path -Leaf $ReleaseZip)")
        Write-Host "Release Zip SHA-256: $zipHash"
    }

    [System.IO.File]::WriteAllLines($outFile, $lines, [System.Text.UTF8Encoding]::new($false))
    Write-Host "Wrote provenance manifest to: $outFile"
} finally {
    Pop-Location
}
