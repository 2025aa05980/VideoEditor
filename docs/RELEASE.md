# Releasing Framelark

## One-time setup (maintainer)

1. **Record the missing media hashes.** On a trusted connection, run `python3 scripts/fetch_media.py --record-missing`. Then check the FFmpeg tarball against its PGP signature from ffmpeg.org, and the libvpx tarball against the tag on github.com/webmproject/libvpx. Commit `media/manifest.json`. CI refuses to build until this is done.
2. **Set the contact address.** Put it in `brand.json` (`contact`) for the LGPL source offer and security reports, then run `python3 scripts/third_party.py`.
3. **Pin the GitHub Actions.** Pin each action in `.github/workflows/ci.yml` to a commit SHA.

## Making a release

1. Update the version in `src-tauri/tauri.conf.json`, `Cargo.toml` (workspace) and `app/package.json`.
2. Push a tag `vX.Y.Z`. CI then:
   - runs the checks (secret scan, audits, clippy)
   - builds LGPL FFmpeg for Windows
   - runs e2e on Linux
   - runs `release.sh` on macOS arm64, macOS x86_64 and Windows: tests, build, smoke test of the shipped FFmpeg, no-network smoke test, checksums and SBOM
3. Download the `framelark-*` artefacts. Each holds:
   - **macOS**: `Framelark-<ver>-macos-<arch>-UNSIGNED-TEST-BUILD.dmg` and `.app.tar.gz`
   - **Windows**: `Framelark-<ver>-windows-x64-UNSIGNED-TEST-BUILD-setup.exe` and `.msi`
   - `SHA256SUMS.txt`, a CycloneDX SBOM and `THIRD_PARTY_LICENSES.md`
4. Publish the checksums next to the downloads.

To build locally, run `make media` and then `make release-mac` (on a Mac) or `make release-win` (on Windows in Git Bash). On Windows, first build FFmpeg with `bash scripts/build_ffmpeg.sh win64 media/cache/src ffmpeg-win` on Linux or WSL, then run `python scripts/fetch_media.py --platform win --ffmpeg-from ffmpeg-win`.

## Signing (when certificates exist)

- **macOS**:
  - Set `APPLE_SIGNING_IDENTITY` (a Developer ID Application certificate in the keychain).
  - For notarisation, set `APPLE_ID`, `APPLE_PASSWORD` (an app-specific password) and `APPLE_TEAM_ID`.
  - In CI, put the .p12 in a secret and import it into a temporary keychain.
- **Windows**: set `WINDOWS_CERTIFICATE_THUMBPRINT` and add `bundle.windows.certificateThumbprint`, or configure a `signCommand` for a cloud HSM.
- **When it is signed**: `release.sh` drops the UNSIGNED label automatically when these are set.
- **Never commit** a certificate, key or password. The secret scan and `.gitignore` block common key files.

## First run of an unsigned test build

These are the normal steps the systems offer for apps from outside their stores. Do not turn off Gatekeeper, SmartScreen or any other protection.

**macOS 12 or later**
1. Open the .dmg and drag Framelark to Applications.
2. In Applications, **Control-click** (or right-click) Framelark and choose **Open**.
3. In the dialog that says the developer cannot be verified, choose **Open**.
4. On macOS 15 or later, if there is no Open button: try to open the app once, then go to **System Settings → Privacy & Security**, scroll to the message about Framelark and choose **Open Anyway**. Confirm with your password.

You only need to do this the first time.

**Windows 10 or 11**
1. Run the setup file.
2. If SmartScreen says "Windows protected your PC", choose **More info**, check that the file name matches the download and its checksum matches `SHA256SUMS.txt`, then choose **Run anyway**.
3. The installer installs for the current user only and needs no administrator rights.

**Checking a download**
- macOS: `shasum -a 256 <file>`
- Windows PowerShell: `Get-FileHash <file>`

Compare the result with `SHA256SUMS.txt`.

## Installer sizes

See `DECISIONS.md` D12. The current estimates are a macOS .dmg of about 60–80 MB and a Windows setup of about 230–260 MB, which includes the offline WebView2 runtime. `release.sh` prints the exact sizes. Put them in the release notes.
