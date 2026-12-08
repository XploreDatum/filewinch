# Releasing Filewinch

A release is a `v<version>` tag. GitHub Actions builds Windows and Linux and makes a **draft**
release; a Mac builds, signs and notarizes the macOS disk image and attaches it; then a person
reads the draft and publishes it.

| Platform | Built by | Files |
|---|---|---|
| macOS 13+ (universal) | `scripts/release-mac.sh` on a Mac | `Filewinch-<v>-macos-universal.dmg` |
| Windows x64 | `.github/workflows/release.yml` (`scripts/package-windows.ps1`) | `Filewinch-<v>-windows-x64.msi`, `.zip` |
| Microsoft Store (Windows x64) | `.github/workflows/release.yml` (`scripts/package-msix.ps1`), when [set up](#microsoft-store-optional) | `Filewinch-<v>-windows-x64.msix`: unsigned, a workflow artifact for Partner Center, never on the release |
| Linux x86_64, aarch64 | `.github/workflows/release.yml` (`scripts/package-linux.sh`) | `Filewinch-<v>-<arch>.AppImage`, `filewinch-<v>-linux-<arch>.tar.gz` |
| All | release workflow, then `release-mac.sh --upload` | `SHA256SUMS` (+ `SHA256SUMS.minisig` when minisign is set up) |

## Every release

1. Set the version in the root `Cargo.toml` (`[workspace.package] version`). It's compiled
   into every binary: the macOS Info.plist, the Windows version resource and the HTTP
   User-Agent.
2. Date the version's section in `CHANGELOG.md` (`## [0.9.0] - 2026-11-20`) and its
   `<release version="0.9.0" date="...">` in `packaging/linux/app.xpdt.filewinch.metainfo.xml`.
   The release workflow refuses a tag without both.
3. Commit, tag and push: `git tag v0.9.0 && git push origin v0.9.0`.
4. Wait for the **Release** workflow. It ends with a draft release holding the Windows and
   Linux files, `SHA256SUMS` and the release notes (from `scripts/release-notes.md.tmpl` and
   the CHANGELOG section).
5. On the Mac, from a clean checkout of the tag:
   `scripts/release-mac.sh 0.9.0 --upload`
   This builds both architectures, signs (hardened runtime, secure timestamp), notarizes and
   staples the app and the disk image, checks them with `codesign` and `spctl`, attaches the
   `.dmg` to the draft and adds its line to `SHA256SUMS`.
6. Open the draft on GitHub, read the notes, and publish it.
7. If the Store MSIX is set up, download the run's `store-msix-windows-x64-<v>` artifact and
   submit it in Partner Center ([Microsoft Store](#microsoft-store-optional)).

`scripts/release-mac.sh 0.9.0 --no-notarize --allow-dirty` is a dry run: it builds, signs and
verifies but doesn't notarize or upload.

## Lean builds and crash-report symbols

Release builds use `--no-default-features --features backends`: every backend, without the
app's `dev-tools` feature (Rune's headless `--snap`/`--tree`/`--script`, the demo scenes and their
data, `--look`/`--appearance`). A release binary given one of those flags says it isn't available
and exits. `cargo run`, the tests and `scripts/screens.sh` keep the dev tools (default features).

The root `Cargo.toml`'s `[profile.release]` builds with fat LTO, one codegen unit and line
tables, then strips the binary. The symbols are kept, never shipped:

| Platform | Symbols | Where |
|---|---|---|
| macOS | `filewinch.dSYM` per architecture (rustc runs `dsymutil` before stripping) | `dist/mac/symbols/<v>/<arch>/` on the Mac that built it; keep it for every published version |
| Windows | `filewinch.pdb` (the build sets `CARGO_PROFILE_RELEASE_STRIP=none`, so the linker writes it; the exe holds only its id) | the workflow artifact `symbols-windows-x64-<v>` (90 days; never on the release) and `dist/windows/symbols/<v>/` locally |
| Linux | none kept: the binary is stripped | |

To read a macOS crash report: `atos -o dist/mac/symbols/<v>/arm64/filewinch.dSYM/Contents/Resources/DWARF/filewinch-* -arch arm64 -l <load address> <addresses>`
(the DWARF file inside keeps rustc's hashed name; each dSYM is about 160 MB).
The disk image is LZMA (`ULMO`) and holds only `Filewinch.app`, the `Applications` link,
`.background/background.tiff` and Finder's `.DS_Store`; `release-mac.sh` mounts the finished
image and fails if anything else is there.

## One-time setup

### macOS notarization profile

The Developer ID certificate ("Developer ID Application: XPLOREDATUM TECHNOLOGIES LLP
(SUHRWJYB95)") must be in the login keychain. Store an App Store Connect API key for
`notarytool` once:

```sh
xcrun notarytool store-credentials filewinch-notary \
  --key ~/.appstoreconnect/private_keys/AuthKey_<KEY ID>.p8 \
  --key-id <KEY ID> \
  --issuer <issuer UUID>
```

The key id is in the `.p8` file's name. The issuer UUID is in App Store Connect under
Users and Access > Integrations > App Store Connect API, above the keys table. The key needs the
Developer role. `release-mac.sh` stops with this command if the profile is missing.

### Windows code signing (optional)

Without it, Windows builds are unsigned and the release notes tell people how to get past
SmartScreen (More info, then Run anyway). To sign with
[Azure Trusted Signing](https://learn.microsoft.com/azure/trusted-signing/) (now "Artifact
Signing"), set these on the GitHub repo (Settings > Secrets and variables > Actions):

| Kind | Name | Value |
|---|---|---|
| Secret | `AZURE_TENANT_ID` | the Microsoft Entra tenant id |
| Secret | `AZURE_CLIENT_ID` | an app registration's client id |
| Secret | `AZURE_CLIENT_SECRET` | a client secret of that app registration |
| Variable | `AZURE_SIGNING_ENDPOINT` | the account's endpoint, e.g. `https://eus.codesigning.azure.net/` |
| Variable | `AZURE_SIGNING_ACCOUNT` | the Trusted Signing account name |
| Variable | `AZURE_SIGNING_PROFILE` | the certificate profile name |

The app registration needs the "Trusted Signing Certificate Profile Signer" role on the
account. With all six set, the workflow signs `Filewinch.exe` (before it's zipped and packed
into the MSI) and the MSI, and checks both signatures. With only some set, the run fails
instead of shipping unsigned by accident.

### Microsoft Store (optional)

The Store build is an MSIX package that the release workflow packs, unsigned, from the same
`Filewinch.exe` as the zip and the MSI (signed, when Windows code signing is set up). Partner
Center signs it on submission, so the workflow never signs the `.msix`, even with Azure signing
configured. Inside the package Windows gives Filewinch the package's AppUserModelID, so the app
doesn't set its own there (`filewinch_os::is_packaged`).

Reserve the name and create the app in Partner Center (an **MSIX or PWA app** product, under the
company account), then copy its identity from **Product management > Product identity** into
these GitHub repo variables (Settings > Secrets and variables > Actions > Variables):

| Kind | Name | Value (Product identity field) |
|---|---|---|
| Variable | `MSIX_IDENTITY_NAME` | Package/Identity/Name, e.g. `12345XploreDatum.Filewinch` |
| Variable | `MSIX_PUBLISHER` | Package/Identity/Publisher, the whole `CN=...` string |
| Variable | `MSIX_PUBLISHER_DISPLAY_NAME` | Package/Properties/PublisherDisplayName |

With none set the workflow skips the MSIX (with a notice); with only some set, or a publisher
that doesn't start with `CN=`, the run fails. With all three, the Windows job fills in
`packaging/windows/msix/AppxManifest.xml.in`, stages the exe, `filewinch.ico`, `LICENSE`,
`README.md` and `packaging/windows/msix/Assets/`, indexes the logo variants into `resources.pri`
with MakePri and packs `Filewinch-<v>-windows-x64.msix` with MakeAppx (both from the newest
Windows SDK on the runner). The package version is the release version with a fourth part of 0,
which the Store reserves. Download it from the run's `store-msix-windows-x64-<v>` artifact and
upload it under the product's submission (Packages). `scripts/package-msix.sh` packs the same
MSIX on a Mac or Linux from the release zip.

Submission notes:

- **Restricted capability.** Partner Center asks why the package declares `runFullTrust`:
  Filewinch is a desktop (Win32) app; it opens network connections to the servers people add,
  runs their chosen external editor, and reads and writes files anywhere they choose, which the
  AppContainer sandbox doesn't allow. Don't add `unvirtualizedResources`: the Store refused it
  (certification, 8 Dec 2026). The package keeps AppData virtualization on and puts the cache
  that other apps open (edit-in-place copies, drag-out staging) in its own
  `%LOCALAPPDATA%\Packages\<family name>\LocalCache\Filewinch`, a real folder
  (`filewinch_os::dirs`).
- **The licence.** The listing must disclose that Filewinch offers an optional one-time US$14
  licence, sold through Polar, that removes the banner (Store policy 10.8.4), and the
  submission's **third-party purchase API** option must be ticked (policy 10.8.2), because the
  purchase doesn't use the Microsoft Store's commerce system.

### minisign signature on SHA256SUMS (optional)

```sh
brew install minisign      # or: apt install minisign
minisign -G -p filewinch.pub -s filewinch.key            # asks for a password
```

Keep `filewinch.key` and its password somewhere safe and offline (a password manager). Then on
the GitHub repo set:

| Kind | Name | Value |
|---|---|---|
| Secret | `MINISIGN_SECRET_KEY` | the whole contents of `filewinch.key` |
| Secret | `MINISIGN_PASSWORD` | its password (leave unset for a key made with `-W`, no password) |
| Variable | `MINISIGN_PUBLIC_KEY` | the second line of `filewinch.pub` (starts with `RW`) |

The workflow then writes `SHA256SUMS.minisig`, and the notes show how to check it. Because
`release-mac.sh --upload` changes `SHA256SUMS`, it re-signs it when the release has a
signature; point it at the key: `FILEWINCH_MINISIGN_KEY=/path/to/filewinch.key`. It refuses to
upload rather than leave a signature that doesn't match.

## Building locally

Cargo writes to `<repo>/target` unless told otherwise. To build somewhere else on your machine
(e.g. an external drive), create `.cargo/config.toml`. It's gitignored, so it stays yours:

```toml
[build]
target-dir = "/Volumes/MyDrive/filewinch-target"
```

`CARGO_TARGET_DIR` works too and wins over the file.

## Updating Rune

Rune is a git dependency pinned to a `dev` revision in the root `Cargo.toml`. To update, pick
the new revision, compare Rune's root `Cargo.toml` `[patch.crates-io]` table at that revision
with ours, use the same `rev` for Rune and every patch, then run `cargo fetch` (it rewrites
`Cargo.lock` for the new revision) and the tests.
