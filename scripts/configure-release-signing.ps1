param(
    [string]$Repository = 'davehorner/1-visible-dave',
    [string]$Directory = (Join-Path $env:LOCALAPPDATA 'VisibleDave/release-signing'),
    [switch]$SkipUpload
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'This setup script uses Windows DPAPI to protect the local password backup.' }
if ($Repository -notmatch '^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$') { throw 'Expected owner/repository' }
if (!$SkipUpload) { $null = Get-Command gh -ErrorAction Stop }
$Directory = [IO.Path]::GetFullPath($Directory)
New-Item -ItemType Directory -Force -Path $Directory | Out-Null
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User
# Change only the DACL; Set-Acl can try to write the SACL and require admin privileges.
& icacls.exe $Directory /inheritance:r /grant:r "*$($sid.Value):(OI)(CI)F" | Out-Null
if ($LASTEXITCODE) { throw 'Could not protect the signing directory' }
$keyPath = Join-Path $Directory 'visible-dave-release.p12'
$backupPath = Join-Path $Directory 'credentials.clixml'
if (!$SkipUpload -and !(Test-Path -LiteralPath $keyPath)) {
    $existing = (& gh secret list --repo $Repository --json name) | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Could not check existing signing secrets' }
    if (@($existing.name) -contains 'ANDROID_KEYSTORE_BASE64') {
        throw 'Repository already has an Android signing key. Restore the matching local key instead of generating a replacement.'
    }
}
if (Test-Path -LiteralPath $backupPath) {
    if (!(Test-Path -LiteralPath $keyPath)) { throw 'Password backup exists but the signing key is missing. Restore it; do not replace the release key.' }
    $credentials = Import-Clixml -LiteralPath $backupPath
} else {
    if (Test-Path -LiteralPath $keyPath) { throw 'Signing key exists without its password backup. Refusing to overwrite it.' }
    $keytool = (Get-Command keytool -ErrorAction SilentlyContinue).Source
    if (!$keytool) {
        $keytool = @(
            "$env:JAVA_HOME/bin/keytool.exe",
            'C:/Program Files/Android/Android Studio/jbr/bin/keytool.exe',
            'C:/Program Files/Java/jdk-21/bin/keytool.exe'
        ) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    }
    if (!$keytool) { throw 'Set JAVA_HOME to an installed JDK or put keytool on PATH.' }
    $password = [Convert]::ToBase64String([Security.Cryptography.RandomNumberGenerator]::GetBytes(32))
    $credentials = [pscustomobject]@{
        Alias = 'visible-dave-android-signing'
        Password = ConvertTo-SecureString -String $password -AsPlainText -Force
    }
    # Save recovery material before generation, so a failed upload never rotates the key.
    $credentials | Export-Clixml -LiteralPath $backupPath
    $previousPassword = $env:VISIBLE_DAVE_KEYGEN_PASSWORD
    try {
        $env:VISIBLE_DAVE_KEYGEN_PASSWORD = $password
        & $keytool -genkeypair -storetype PKCS12 -keystore $keyPath -alias $credentials.Alias `
            -keyalg RSA -keysize 3072 -sigalg SHA256withRSA -validity 36500 `
            -dname 'CN=Visible Dave' -storepass:env VISIBLE_DAVE_KEYGEN_PASSWORD `
            -keypass:env VISIBLE_DAVE_KEYGEN_PASSWORD -noprompt
        if ($LASTEXITCODE) { throw 'Android signing key generation failed' }
    } finally {
        $env:VISIBLE_DAVE_KEYGEN_PASSWORD = $previousPassword
        $password = $null
    }
}

function Set-RepositorySecret([string]$Name, [string]$Value) {
    $start = [Diagnostics.ProcessStartInfo]::new((Get-Command gh -ErrorAction Stop).Source)
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    foreach ($argument in @('secret','set',$Name,'--repo',$Repository)) { $start.ArgumentList.Add($argument) }
    $process = [Diagnostics.Process]::Start($start)
    $process.StandardInput.Write($Value)
    $process.StandardInput.Close()
    $null = $process.StandardOutput.ReadToEnd()
    $failure = $process.StandardError.ReadToEnd()
    $process.WaitForExit()
    if ($process.ExitCode) { throw "Could not store repository secret $Name`: $failure" }
    Write-Output "Configured repository secret: $Name"
}

if (!$SkipUpload) {
    $password = [Net.NetworkCredential]::new('', $credentials.Password).Password
    try {
        Set-RepositorySecret 'ANDROID_KEYSTORE_BASE64' ([Convert]::ToBase64String([IO.File]::ReadAllBytes($keyPath)))
        Set-RepositorySecret 'ANDROID_KEYSTORE_PASSWORD' $password
        Set-RepositorySecret 'ANDROID_KEY_ALIAS' $credentials.Alias
        Set-RepositorySecret 'ANDROID_KEY_PASSWORD' $password
    } finally { $password = $null }
}
Write-Output "Signing key: $keyPath"
Write-Output "Windows-user-protected password backup: $backupPath"
Write-Output 'Keep this signing key for all future APK updates; it was not added to the repository.'
