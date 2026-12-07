param([switch]$CheckOnly, [switch]$DebugBuild, [switch]$ReleaseApk, [switch]$TunnelTest, [switch]$Benchmark)
$ErrorActionPreference = 'Stop'
if ($ReleaseApk -and $TunnelTest) { throw 'TunnelTest is an opt-in development APK experiment' }
if ($ReleaseApk -and $Benchmark) { throw 'Benchmark is a development APK only option' }
if ($ReleaseApk -and $DebugBuild) { throw 'ReleaseApk requires the optimized Rust build' }
if ($ReleaseApk) {
    foreach ($name in @('ANDROID_KEYSTORE_PATH','ANDROID_KEYSTORE_PASSWORD','ANDROID_KEY_ALIAS','ANDROID_KEY_PASSWORD')) {
        if (![Environment]::GetEnvironmentVariable($name)) { throw "Missing release signing variable: $name" }
    }
}
$projectRoot = Split-Path -Parent $PSScriptRoot
$sdkPath = $env:ANDROID_HOME
if (!$sdkPath) { $sdkPath = Join-Path $env:LOCALAPPDATA 'Android/Sdk' }
$ndkPath = $env:ANDROID_NDK_HOME
if (!$ndkPath) { $ndkPath = Join-Path $sdkPath 'ndk/28.2.13676358' }
$toolchain = Join-Path $ndkPath 'toolchains/llvm/prebuilt/windows-x86_64/bin'
$linker = Join-Path $toolchain 'aarch64-linux-android26-clang.cmd'
if (!(Test-Path -LiteralPath $linker)) { throw "Android NDK linker not found: $linker" }
$env:ANDROID_HOME = $sdkPath
$env:ANDROID_NDK_HOME = $ndkPath
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $linker
$env:CC_aarch64_linux_android = $linker
$env:AR_aarch64_linux_android = Join-Path $toolchain 'llvm-ar.exe'
if (!$env:JAVA_HOME) {
    foreach ($candidate in @('C:/Program Files/Android/Android Studio/jbr','C:/Program Files/Java/jdk-21')) {
        if (Test-Path -LiteralPath (Join-Path $candidate 'lib/jvm.cfg')) {
            $env:JAVA_HOME = $candidate
            break
        }
    }
}
Push-Location $projectRoot
try {
    if ($CheckOnly) {
        $checkArgs = @('check','--locked','-p','brain-viewer','--lib','--target','aarch64-linux-android')
        if ($TunnelTest) { $checkArgs += @('--features','experimental-iox-tunnel') }
        if ($Benchmark) { $checkArgs += @('--features','transport-benchmark') }
        & cargo @checkArgs
        if ($LASTEXITCODE) { throw 'Android check failed' }
        return
    }
    $profile = if ($DebugBuild) { 'debug' } else { 'release' }
    $cargoArgs = @('build','--locked','-p','brain-viewer','--lib','--target','aarch64-linux-android')
    if ($TunnelTest) { $cargoArgs += @('--features','experimental-iox-tunnel') }
    if ($Benchmark) { $cargoArgs += @('--features','transport-benchmark') }
    if (!$DebugBuild) { $cargoArgs += '--release' }
    & cargo @cargoArgs
    if ($LASTEXITCODE) { throw 'Android Rust build failed' }
    $destination = Join-Path $projectRoot 'android/app/src/main/jniLibs/arm64-v8a'
    New-Item -ItemType Directory -Force -Path $destination | Out-Null
    Copy-Item -LiteralPath "target/aarch64-linux-android/$profile/libbrain_viewer.so" -Destination $destination
    Push-Location (Join-Path $projectRoot 'android')
    try {
        $gradleTask = if ($ReleaseApk) { 'assembleRelease' } else { 'assembleDebug' }
        & .\gradlew.bat --no-daemon $gradleTask
        if ($LASTEXITCODE) { throw 'APK packaging failed' }
    } finally { Pop-Location }
} finally { Pop-Location }
