"""Create and verify a native Visible Dave app/DMG using macOS system tools."""
import argparse
import os
from pathlib import Path
import plistlib
import re
import shutil
import struct
import subprocess
import sys
import tempfile


def run(*args, **kwargs):
    return subprocess.run([str(arg) for arg in args], check=True, **kwargs)


def bundle_info(version, minimum_os):
    match = re.fullmatch(r"([0-9]+\.[0-9]+\.[0-9]+)(?:-[0-9A-Za-z.-]+)?", version)
    if not match:
        raise ValueError("Expected MAJOR.MINOR.PATCH[-prerelease] version")
    return {
        "CFBundleIdentifier": "org.visibledave.brain",
        "CFBundleName": "Visible Dave",
        "CFBundleDisplayName": "Visible Dave",
        "CFBundleExecutable": "visible-dave",
        "CFBundlePackageType": "APPL",
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleShortVersionString": match[1],
        "CFBundleVersion": match[1],
        "CFBundleGetInfoString": f"Visible Dave {version}",
        "LSMinimumSystemVersion": minimum_os,
        "NSHighResolutionCapable": True,
        "NSSupportsAutomaticGraphicsSwitching": True,
        "NSPrincipalClass": "NSApplication",
        "NSCameraUsageDescription": "Scan QR codes to join a Visible Dave music session.",
        "NSBluetoothAlwaysUsageDescription": "Connect nearby music players and synchronize playback over Bluetooth.",
        "NSLocalNetworkUsageDescription": "Discover nearby e_midi players and synchronize playback over your local network.",
        "NSBonjourServices": ["_e-midi._tcp"],
    }


def smoke_test(binary, folder):
    # Exercise dyld and the real CLI without requiring a GPU or reconstructing MRI.
    triangle = folder / "triangle.stl"
    triangle.write_bytes(bytes(80) + struct.pack("<I12fH", 1, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0))
    result = run(binary, "--inspect", triangle, cwd=folder, capture_output=True, text=True, timeout=30)
    if "3 vertices; 1 triangles" not in result.stdout:
        raise RuntimeError(f"Unexpected packaged app result: {result.stdout!r} {result.stderr!r}")
    print(result.stdout.strip())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--version", required=True)
    parser.add_argument("--arch", required=True, choices=("arm64", "x86_64"))
    parser.add_argument("--output", type=Path, default=Path("release"))
    args = parser.parse_args()
    info = bundle_info(args.version, os.environ.get("MACOSX_DEPLOYMENT_TARGET", "13.0"))
    if sys.platform != "darwin":
        parser.error("DMG packaging requires macOS")
    binary = args.binary.resolve(strict=True)
    run("lipo", binary, "-verify_arch", args.arch)
    dependencies = run("otool", "-L", binary, capture_output=True, text=True).stdout
    for line in dependencies.splitlines()[1:]:
        library = line.strip().split(" (", 1)[0]
        if library and not library.startswith(("/usr/lib/", "/System/Library/")):
            raise RuntimeError(f"Unbundled runtime dependency: {library}")
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    dmg = output / f"visible-dave-{args.version}-macos-{args.arch}.dmg"
    if dmg.exists():
        raise FileExistsError(dmg)
    instructions = (
        f"Visible Dave {args.version} - macOS {args.arch}\n\n"
        "Drag Visible Dave.app to Applications, then launch it from there.\n"
        f"Deployment target: macOS {info['LSMinimumSystemVersion']} or later.\n"
        "Choose arm64 for Apple Silicon or x86_64 for Intel.\n"
        "The MRI data, reconstruction code and music are embedded in the app.\n"
        "Allow local-network access when using discovery or shared playback.\n"
        "Bonjour is supplied by macOS; no separate runtime installation is needed.\n"
        "The app is ad-hoc signed, not Developer ID signed or Apple-notarized.\n"
        "Gatekeeper may block its first launch. Sigstore signatures verify the\n"
        "download's origin and integrity but do not replace Apple notarization.\n"
    )
    readme = output / f"README-MACOS-{args.arch}.txt"
    with tempfile.TemporaryDirectory(prefix="visible-dave-dmg-") as work:
        work = Path(work)
        stage = work / "stage"
        app = stage / "Visible Dave.app"
        contents = app / "Contents"
        executable = contents / "MacOS/visible-dave"
        executable.parent.mkdir(parents=True)
        resources = contents / "Resources"
        resources.mkdir()
        shutil.copy2(binary, executable)
        executable.chmod(0o755)
        with (contents / "Info.plist").open("wb") as file:
            plistlib.dump(info, file)
        root = Path(__file__).resolve().parent.parent
        shutil.copytree(root / "assets" / "licenses", resources / "licenses", dirs_exist_ok=True)
        shutil.copy2(root / "assets/Inter-OFL.txt", resources)
        (stage / "README-MACOS.txt").write_text(instructions, encoding="utf-8")
        (stage / "Applications").symlink_to("/Applications", target_is_directory=True)
        run("plutil", "-lint", contents / "Info.plist")
        run("codesign", "--force", "--sign", "-", app)
        run("codesign", "--verify", "--deep", "--strict", app)
        smoke_test(executable, work)
        # Automatic source-folder sizing underestimates the filesystem space for
        # large embedded Rust binaries on recent macOS runners. Reserve headroom
        # explicitly; UDZO still compresses unused blocks out of the download.
        payload = sum(path.lstat().st_size for path in stage.rglob("*") if not path.is_symlink())
        size_mb = max(256, (payload * 2 + 128 * 1024**2 + 1024**2 - 1) // 1024**2)
        run("hdiutil", "create", "-volname", "Visible Dave", "-fs", "HFS+", "-size", f"{size_mb}m", "-srcfolder", stage, "-format", "UDZO", dmg)
        run("hdiutil", "verify", dmg)
        mount = work / "mounted"
        run("hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", mount, dmg)
        try:
            mounted_app = mount / "Visible Dave.app"
            run("codesign", "--verify", "--deep", "--strict", mounted_app)
            smoke_test(mounted_app / "Contents/MacOS/visible-dave", work)
            if not (mount / "Applications").is_symlink():
                raise RuntimeError("DMG is missing its Applications shortcut")
        finally:
            run("hdiutil", "detach", mount)
    readme.write_text(instructions, encoding="utf-8")
    print(f"Created and verified {dmg}")


if __name__ == "__main__":
    main()
