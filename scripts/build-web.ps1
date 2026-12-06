param([switch]$ReleaseBuild,[switch]$Serve,[string]$PublicUrl='/',[string]$OutputDirectory='dist/web')
$ErrorActionPreference='Stop'
$env:NO_COLOR='true'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $buildArgs=@($(if ($Serve) {'serve'} else {'build'}))
    if ($ReleaseBuild) {$buildArgs+='--release'}
    $buildArgs+=@('--locked','--public-url',$PublicUrl,'--dist',$OutputDirectory)
    & trunk @buildArgs
    if ($LASTEXITCODE) {throw 'WASM build failed'}
} finally {Pop-Location}
