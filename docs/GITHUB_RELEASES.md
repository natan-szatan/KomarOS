# GitHub releases

This document describes what a KomarOS GitHub release contains and how the
release workflow produces it.

## Trigger

`.github/workflows/release.yml` runs on a tag matching `v*` (for example
`v0.2.0`). A release is only created if the package, AppImage and ISO jobs all
succeed; a failing build publishes nothing.

## Assets

| Asset | Purpose |
| --- | --- |
| `komaros_<version>_amd64.deb` | application package (daemon, CLI, panel, services) |
| `komaros-installer_<version>_amd64.deb` | full-system installer tool |
| `komaros-installer-x86_64.AppImage` | portable installer |
| `KomarOS-Live-x86_64.iso` | live system |
| `KomarOS-Installer-x86_64.iso` | graphical installer |
| `SHA256SUMS` | checksums of every binary artifact |
| `update-manifest.json` | signed update description |
| `update-manifest.json.sig` | base64 Ed25519 signature over the manifest bytes |

Asset names are part of the update contract: the updater looks up
`update-manifest.json` and `update-manifest.json.sig` by exact name.

## Signed manifest

```json
{
  "version": "0.2.0",
  "channel": "stable",
  "notes": "changes in this release",
  "url": "https://github.com/OWNER/KomarOS/releases/download/v0.2.0/komaros_0.2.0_amd64.deb",
  "sha256": "<64 hex characters>",
  "appimage_url": "https://github.com/.../komaros-installer-x86_64.AppImage",
  "appimage_sha256": "<64 hex characters>",
  "iso_url": "https://github.com/.../KomarOS-Live-x86_64.iso",
  "iso_sha256": "<64 hex characters>"
}
```

The signature covers the exact bytes of this file. The updater verifies it with
the Ed25519 public key from `updates.public_key` before parsing anything.

## Signing secret

1. Generate a key pair once: `scripts/release/update-sign.py keygen --out keys/`.
2. Put the public key into `[updates] public_key` in the distributed
   configuration (`packaging/etc/komaros.toml`) and in the panel documentation.
3. Add the private key PEM to GitHub: Settings → Secrets and variables →
   Actions → `UPDATE_SIGNING_KEY`.
4. Delete the local private key after the secret exists.

Losing the private key means users must install the next release manually.
Rotating it requires shipping a configuration with the new public key before
signing releases with the new key.

## Manual release

```bash
cargo build --release --workspace
packaging/debian/build-deb.sh
sudo packaging/iso/build-iso.sh

scripts/release/update-sign.py manifest \
  --version 0.2.0 --channel stable \
  --deb dist/linux/komaros_0.2.0_amd64.deb \
  --appimage dist/linux/komaros-installer-x86_64.AppImage \
  --iso dist/iso/KomarOS-Live-x86_64.iso \
  --key /secure/update-key.pem --out dist/release \
  --base-url https://github.com/OWNER/KomarOS/releases/download/v0.2.0

gh release create v0.2.0 dist/release/* \
  --title "KomarOS 0.2.0" --notes-file CHANGELOG.md
```

## Tagging

- Tags are annotated: `git tag -a v0.2.0 -m "KomarOS 0.2.0"`.
- Tags are never moved. A bad release gets a new patch version.
- Pre-releases use a suffix (`v0.3.0-rc1`) and are published as pre-releases, so
  the `beta` channel can see them while `stable` ignores them.

## Verification by users

```bash
sha256sum -c SHA256SUMS
```

The updater reports `signature_verified` in `update-status.json` and in
`GET /api/system/updates`; a release without a valid signature never reaches the
download step.
