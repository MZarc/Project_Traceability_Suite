<#
.SYNOPSIS
  Rebuilds the desktop UI bundle that gets embedded into the Rust/Tauri app.
.DESCRIPTION
  Runs Vite over ui-src/client and copies the resulting static bundle into
  src-tauri/ui. Node is only needed for this step - the shipped .exe is pure Rust.
.EXAMPLE
  ./build-ui.ps1
#>
# NOTE: #requires must sit after the help block or the parser rejects
# [CmdletBinding()]/param() below it.
#requires -Version 5.1
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$client = Join-Path $here 'client'
# PS 5.1 Join-Path takes only two positional args - nest the second one.
$out = Join-Path (Split-Path -Parent $here) (Join-Path 'src-tauri' 'ui')

if (-not (Test-Path (Join-Path $client 'node_modules'))) {
  Write-Host 'Installing UI dependencies (one time)...'
  Push-Location $client
  npm install --no-audit --no-fund
  Pop-Location
}

Write-Host 'Building the UI bundle...'
Push-Location $client
try { npx vite build }
finally { Pop-Location }

New-Item -ItemType Directory -Force -Path $out | Out-Null
# Clean stale files first: the output dir otherwise accumulates every past
# bundle, and production builds (custom-protocol) embed ALL of it into the exe.
Get-ChildItem $out -Force | Remove-Item -Recurse -Force
Copy-Item (Join-Path $client 'dist\*') $out -Recurse -Force
Write-Host "Copied to $out"
Write-Host 'Now run: cargo build --release  (from the rust-tauri folder)'