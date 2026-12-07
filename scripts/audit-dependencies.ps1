param([switch]$IncludePinned)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
$manifests = @('Cargo.toml', 'vendor/e-midi/Cargo.toml')
foreach ($manifest in $manifests) {
    Write-Output "Dependency audit: $manifest"
    $auditArgs = @('upgrade', '--manifest-path', (Join-Path $projectRoot $manifest), '--incompatible', 'allow', '--dry-run', '--verbose')
    if ($IncludePinned) { $auditArgs += @('--pinned', 'allow') }
    & cargo @auditArgs
    if ($LASTEXITCODE) { throw "Dependency audit failed: $manifest" }
}
