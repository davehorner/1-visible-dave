# Signed APK and EXE releases

The **Signed APK and EXE release** workflow builds Windows x86-64 and Android
arm64 release binaries from the same immutable commit (the version tag when
publishing, or a selected source ref for an unpublished rehearsal). It uploads:

- `visible-dave-VERSION-windows-x86_64.exe` (GUI executable with static MSVC runtime)
- `visible-dave-VERSION-android-arm64.apk` (Android release-key signed APK)
- `SHA256SUMS` and `BUILD-INFO.txt`
- `README-WINDOWS.txt` with runtime prerequisites
- A `.sigstore.json` signature bundle for each of those files

Every bundle is signed with GitHub Actions OIDC through Sigstore and verified
before publishing. This requires no Windows certificate or stored Sigstore key.
The EXE has a verifiable release signature, but no Authenticode publisher signature;
Sigstore does not remove Windows SmartScreen prompts.

The Windows EXE requires the **64-bit Bonjour runtime** (`dnssd.dll`) even before
LAN discovery is selected, because zeroconf links its Windows backend at startup.
See [zeroconf's Windows prerequisites](https://github.com/windy1/zeroconf-rs#prerequisites).
The EXE is not fully self-contained; its MSVC runtime is static, but Bonjour must
be installed. CI installs Bonjour and runs a headless CLI startup smoke test.
Our downloads **do not redistribute Apple's Bonjour DLLs or installer**. Obtain
Bonjour separately under Apple's applicable terms. The workflow uploads only our
named EXE and Windows instructions from the Windows build; installing Bonjour on
a CI runner does not add its binaries to the download.

The vendored zeroconf README points to [Apple's Bonjour information and
licensing resources](https://developer.apple.com/licensing-trademarks/bonjour/).
Apple describes the open-source implementation as Apache 2.0; that is distinct
from asserting redistribution rights for an Apple-supplied Windows binary package.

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

The same command works for APKs and `SHA256SUMS`. After verifying the checksum
manifest's signature, `sha256sum -c SHA256SUMS` verifies the downloaded binaries
and build information. Manual runs use the workflow branch's identity (for
example `@refs/heads/main`) rather than the built tag; choose that expected
identity explicitly. `BUILD-INFO.txt` records both the source commit and workflow.

Official references: [Android app signing](https://developer.android.com/studio/publish/app-signing)
and [Sigstore blob signing](https://docs.sigstore.dev/cosign/signing/signing_with_blobs/).
