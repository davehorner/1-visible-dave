# Signed APK, EXE and DMG releases

The **Signed APK, EXE and DMG release** workflow builds Windows x86-64, Android
arm64 and native macOS Apple Silicon/Intel binaries from the same immutable commit (the version tag when
publishing, or a selected source ref for an unpublished rehearsal). It uploads:

- `visible-dave-VERSION-windows-x86_64.exe` (GUI executable with Bonjour discovery)
- `visible-dave-VERSION-windows-x86_64-portable.exe` (GUI executable without Bonjour)
- `visible-dave-VERSION-android-arm64.apk` (Android release-key signed APK)
- `visible-dave-VERSION-macos-arm64.dmg` (Apple Silicon app)
- `visible-dave-VERSION-macos-x86_64.dmg` (Intel app)
- `SHA256SUMS` and `BUILD-INFO.txt`
- `README-WINDOWS.txt` and `README-WINDOWS-portable.txt` with runtime prerequisites
- `README-MACOS-arm64.txt` and `README-MACOS-x86_64.txt` with installation details
- A `.sigstore.json` signature bundle for each of those files

Every bundle is signed with GitHub Actions OIDC through Sigstore and verified
before publishing. This requires no Windows certificate or stored Sigstore key.
The EXE has a verifiable release signature, but no Authenticode publisher signature;
Sigstore does not remove Windows SmartScreen prompts.

The **portable Windows EXE does not require Bonjour**. It retains embedded music,
local iceoryx2 IPC, hosting, browser join links, shared playback and manual TCP
joining. It cannot automatically discover or advertise hosts using Bonjour.
Copy `tcp/HOST:7447` to the clipboard, then choose **Join copied address**.
Use the host's LAN address; browser WebSocket pairing links are a different protocol.
The MSVC runtime is statically linked in both Windows editions.

`cargo build --release -p brain-viewer --bin visible-dave --features scripting` builds the portable
edition by default on Windows. Use `--features scripting,bonjour` for automatic discovery.
For scripted joining, set `VISIBLE_DAVE_NETWORK=join` and
`VISIBLE_DAVE_NETWORK_ENDPOINT=tcp/HOST:7447` before launching.

CI checks both normal and delay-load imports in the portable PE file for Bonjour
DLLs and runs its CLI startup smoke test without installing Bonjour. The
separate Bonjour-enabled EXE requires the **64-bit Bonjour runtime** (`dnssd.dll`) even before
LAN discovery is selected, because zeroconf links its Windows backend at startup.
See [zeroconf's Windows prerequisites](https://github.com/windy1/zeroconf-rs#prerequisites).
That edition is not fully self-contained; its MSVC runtime is static, but Bonjour must
be installed. CI installs Bonjour and runs a headless CLI startup smoke test.
Our downloads **do not redistribute Apple's Bonjour DLLs or installer**. Obtain
Bonjour separately under Apple's applicable terms. The workflow uploads only our
named EXEs and Windows instructions from the Windows builds; installing Bonjour on
a CI runner does not add its binaries to the download.

The vendored zeroconf README points to [Apple's Bonjour information and
licensing resources](https://developer.apple.com/licensing-trademarks/bonjour/).
Apple describes the open-source implementation as Apache 2.0; that is distinct
from asserting redistribution rights for an Apple-supplied Windows binary package.

## macOS packaging

The macOS matrix builds each architecture natively on its macOS 15 runner,
with a macOS 13.0 deployment target and Xcode's Metal compiler. Each DMG contains
`Visible Dave.app`, an Applications shortcut and installation instructions.
Drag the app to Applications; choose `arm64` for Apple Silicon or `x86_64` for Intel.
MRI data, reconstruction code, fonts and music are embedded. Bonjour uses the
macOS system runtime. The bundle declares local-network discovery usage for
`_e-midi._tcp`; allow local-network access for shared playback.

`scripts/package-macos.py` checks the binary architecture, rejects non-system
dynamic dependencies, writes versioned bundle metadata and ad-hoc signs the app.
It runs the real `--inspect` CLI smoke test before packaging and again from the
mounted, read-only DMG, verifies the app's code signature and verifies the image.
The CLI test checks startup/linking and STL decoding; it does not exercise the GUI,
GPU rendering, audio or a macOS 13 machine.

These downloads are **ad-hoc signed, not Developer ID signed or Apple-notarized**.
No Apple credentials are configured. Gatekeeper may block first launch; the
Sigstore download signature does not replace Apple signing/notarization.
The DMGs, their instructions and their checksums enter the same Sigstore signing
and verification step as the EXE and APK. Publishing waits for both Mac builds.

To package an existing native release binary on a Mac:

```sh
MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --locked --release --target aarch64-apple-darwin -p brain-viewer --bin visible-dave --features scripting
python3 scripts/package-macos.py --binary target/aarch64-apple-darwin/release/visible-dave --version 0.2.1 --arch arm64
```

Use `x86_64-apple-darwin` and `--arch x86_64` for Intel. The build and packaging
deployment targets must match; set `MACOSX_DEPLOYMENT_TARGET` for both commands
when overriding the default.

## One-time Android key setup

Run on Windows with PowerShell 7, a JDK (`JAVA_HOME`) and authenticated GitHub CLI:

```powershell
./scripts/configure-release-signing.ps1
```

This generates a persistent Android release keystore and uploads four encrypted
repository secrets: `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`,
`ANDROID_KEY_ALIAS` and `ANDROID_KEY_PASSWORD`. It never prints private key or
password contents. Reruns reuse the same key; setup refuses to replace an existing
repository signing key when the matching local key is missing. `-SkipUpload` prepares only local
files; `-Directory PATH` chooses their location.

The default backup directory is `%LOCALAPPDATA%/VisibleDave/release-signing`.
Its ACL is restricted to the current Windows user. The password backup uses
Windows DPAPI, bound to that user/machine; it is not a portable password-manager
backup. Preserve the keystore and arrange independent recovery of its password
before retiring that Windows account/machine. Losing or rotating the signing key
prevents normal updates to existing APK installations.

The existing development APK uses a different debug key. Switching an existing
phone from a debug install to this release key may require removing the debug app
first; the workflow does not uninstall anything or alter connected phones.

## Trigger a release

Commit/push the tested source, workflow and mobile submodule pointer first, then:

```powershell
git tag v0.2.0
git push origin v0.2.0
```

Tag pushes build, sign and publish a GitHub release. Tags must have the form
`vMAJOR.MINOR.PATCH` with an optional prerelease suffix. Hyphenated tags create
prereleases. Android `versionName` follows the tag; its increasing `versionCode`
is derived from the workflow run number/attempt.

For a rehearsal, manually run the workflow with a version label such as
`v0.2.0-ci.1`, **source_ref** set to `main` (or a full commit SHA), and **publish** off.
No tag is required or created. It still builds and signs real binaries, saving them as the
`signed-release` workflow artifact, but does not create a GitHub release. Missing
Android secrets fail early. Selecting **publish** requires an existing tag and
builds that tag, ignoring **source_ref**. Existing releases are not silently overwritten.

## Verify a download

Install Cosign, download the file and its signature bundle, and use the expected
release tag (replace `v0.2.0` with the tag you downloaded):

```sh
cosign verify-blob visible-dave-0.2.0-windows-x86_64.exe \
  --bundle visible-dave-0.2.0-windows-x86_64.exe.sigstore.json \
  --certificate-identity 'https://github.com/davehorner/1-visible-dave/.github/workflows/release.yml@refs/tags/v0.2.0' \
  --certificate-oidc-issuer 'https://token.actions.githubusercontent.com'
```

The same command works for APKs, DMGs and `SHA256SUMS`. After verifying the checksum
manifest's signature, `sha256sum -c SHA256SUMS` verifies the downloaded binaries
and build information. Manual runs use the workflow branch's identity (for
example `@refs/heads/main`) rather than the built tag; choose that expected
identity explicitly. `BUILD-INFO.txt` records both the source commit and workflow.

Official references: [Android app signing](https://developer.android.com/studio/publish/app-signing)
and [Sigstore blob signing](https://docs.sigstore.dev/cosign/signing/signing_with_blobs/).

## v0.8.3 Pd editor update

Uses gpui-pd/pd-runtime 0.1.2 with live abstraction and GOP controls, embedded arrays, upstream text layout fixes, native and browser JavaScript consoles, and editable embedded [js name] scripts. The demo cancels earlier animation runs, silences its voice after 15 seconds, and clears bang flashes. Android keeps the clock/navigation bars visible and reserves their safe areas; stationary taps and swipe scrolling remain separate. The floating VU monitor starts at the bottom right and retains volume/mute/drag controls.

Android builds with pd-editor configure libclang and the pinned NDK sysroot for QuickJS binding generation. CI installs LLVM 20.1.8 explicitly. The QuickJS notice ships with APK assets, macOS app resources, and Windows release downloads. e_midi remains at 0.4.0; Cargo.lock selects the shared pd-runtime 0.1.2.
