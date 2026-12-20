param([switch]$CheckOnly, [switch]$DebugBuild, [switch]$ReleaseApk, [string]$Features='pd,pd-editor')
$ErrorActionPreference = 'Stop'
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
$env:CXX_aarch64_linux_android = Join-Path $toolchain 'aarch64-linux-android26-clang++.cmd'
$env:AR_aarch64_linux_android = Join-Path $toolchain 'llvm-ar.exe'
if ($Features.Split(',') -contains 'pd-editor' -or $Features.Split(',') -contains 'pd-timing') {
    # Native QuickJS generates Android bindings using libclang and the NDK sysroot.
    if (!$env:LIBCLANG_PATH) {
        foreach ($candidate in @($toolchain, 'C:/Program Files/LLVM/bin')) {
            if (Test-Path -LiteralPath (Join-Path $candidate 'libclang.dll')) { $env:LIBCLANG_PATH=$candidate; break }
        }
    }
    if (!$env:LIBCLANG_PATH) { throw 'Install LLVM/libclang or set LIBCLANG_PATH for Android JavaScript bindings' }
    $sysroot = Join-Path (Split-Path -Parent $toolchain) 'sysroot'
    $env:BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android = '--sysroot="' + $sysroot.Replace('\','/') + '"'

}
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
        cargo check -p brain-viewer --lib --target aarch64-linux-android --features $Features
        if ($LASTEXITCODE) { throw 'Android check failed' }
        return
    }
    node scripts/compile-android-demo.mjs
    if ($LASTEXITCODE) { throw 'Android demo compilation failed' }
    $profile = if ($DebugBuild) { 'debug' } else { 'release' }
    $cargoArgs = @('build','--locked','-p','brain-viewer','--lib','--target','aarch64-linux-android','--features',$Features)
    if (!$DebugBuild) { $cargoArgs += '--release' }
    & cargo @cargoArgs
    if ($LASTEXITCODE) { throw 'Android Rust build failed' }
    $destination = Join-Path $projectRoot 'android/app/src/main/jniLibs/arm64-v8a'
    New-Item -ItemType Directory -Force -Path $destination | Out-Null
    $targetRoot=if($env:CARGO_TARGET_DIR){$env:CARGO_TARGET_DIR}else{Join-Path $projectRoot 'target'}
    Copy-Item -LiteralPath (Join-Path $targetRoot "aarch64-linux-android/$profile/libbrain_viewer.so") -Destination $destination
    # Nightshade's mesh/texture codecs link the NDK shared C++ runtime.
    Copy-Item -LiteralPath (Join-Path $ndkPath 'toolchains/llvm/prebuilt/windows-x86_64/sysroot/usr/lib/aarch64-linux-android/libc++_shared.so') -Destination $destination
    Push-Location (Join-Path $projectRoot 'android')
    try {
        $gradleTask = if ($ReleaseApk) { 'assembleRelease' } else { 'assembleDebug' }
        & .\gradlew.bat --no-daemon $gradleTask
        if ($LASTEXITCODE) { throw 'APK packaging failed' }
        $apkKind = if ($ReleaseApk) { 'release' } else { 'debug' }
        python ../scripts/test-android-apk.py "app/build/outputs/apk/$apkKind/app-$apkKind.apk"
        if ($LASTEXITCODE) { throw 'APK scanner runtime verification failed' }
    } finally { Pop-Location }
} finally { Pop-Location }
