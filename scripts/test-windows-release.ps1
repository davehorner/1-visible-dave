param(
    [Parameter(Mandatory)][string]$ExePath,
    [string]$WorkingDirectory = [IO.Path]::GetTempPath()
)
$ErrorActionPreference = 'Stop'
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
$work = Join-Path ([IO.Path]::GetFullPath($WorkingDirectory)) ("visible-dave-smoke-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $work | Out-Null
$mesh = Join-Path $work 'triangle.stl'
$writer = [IO.BinaryWriter]::new([IO.File]::Create($mesh))
try {
    $writer.Write([byte[]]::new(80))
    $writer.Write([uint32]1)
    foreach ($value in @(0,0,1, 0,0,0, 1,0,0, 0,1,0)) { $writer.Write([single]$value) }
    $writer.Write([uint16]0)
} finally { $writer.Dispose() }
$stdout = Join-Path $work 'stdout.log'
$stderr = Join-Path $work 'stderr.log'
$process = Start-Process -FilePath $ExePath -ArgumentList @('--inspect', "`"$mesh`"") `
    -WindowStyle Hidden -PassThru -RedirectStandardOutput $stdout -RedirectStandardError $stderr
if (!$process.WaitForExit(30000)) {
    $process.Kill()
    throw "Release smoke test timed out; logs: $work"
}
if ($process.ExitCode -ne 0) { throw "Release EXE failed with exit code $($process.ExitCode); logs: $work" }
$result = Get-Content -LiteralPath $stdout -Raw
if ($result -notmatch '3 vertices; 1 triangles') { throw "Unexpected CLI result; logs: $work" }
Write-Output "Windows release CLI startup verified: $($result.Trim())"
