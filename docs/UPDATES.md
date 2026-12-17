# Updates

KomarOS updates the **application** (daemon, CLI, panel, services). It does not
update the operating system: the kernel, GRUB, XFCE and Debian packages stay
under `apt`. Mixing the two would be unsafe and is not implemented.

## Sources

`/etc/komaros/komaros.toml`:

```toml
[updates]
source = "github"          # "github" or "feed"
repo = "owner/KomarOS"     # used when source = "github"
feed = ""                  # JSON feed URL/path when source = "feed"
channel = "stable"         # stable | beta | nightly
auto_check = true
auto_install = false
check_interval_hours = 24
keep_backups = 3
public_key = "<base64 Ed25519 public key>"
```

- `github` reads `https://api.github.com/repos/<repo>/releases`, selects the
  newest release for the channel and **requires** a release asset
  `update-manifest.json` plus `update-manifest.json.sig`.
- `feed` reads a JSON document:
  `{"version":"0.2.0","channel":"stable","notes":"...","url":"https://.../komaros_0.2.0_amd64.deb","sha256":"..."}`.

The signed GitHub manifest may also carry the Live ISO:

```json
{
  "version": "0.2.0",
  "url": "https://.../komaros_0.2.0_amd64.deb",
  "sha256": "...",
  "iso_url": "https://.../KomarOS-Live-x86_64.iso",
  "iso_sha256": "..."
}
```

`komaros update --check` copies `iso_url` and `iso_sha256` into
`update-status.json`. The live updater (`komaros-live-update`) downloads that
image, verifies the signed checksum and explains that the running live session
cannot replace its own RAM filesystem — write the new ISO to a USB stick.

Channels:

| Channel | Accepted releases |
| --- | --- |
| `stable` | final tags only (`vX.Y.Z`) |
| `beta` | final and pre-release tags, no nightly tags |
| `nightly` | pre-release/nightly tags |

Live media uses `beta` while releases are still marked as pre-releases; an
installed system defaults to `stable`. Server Edition sets
`updates.tag_prefix = "server-v"` (inferred automatically for older
`/etc/komaros/server.toml` files) so only Server releases such as
`server-v0.3.4` are considered; desktop `v*` releases are ignored. The Server
release workflow signs `update-manifest.json` and publishes it with
`update-manifest.json.sig`, the `komaros_<version>_amd64.deb` and the ISO.

## Signature

The manifest is signed over its exact bytes with Ed25519. The signature asset is
base64 in `update-manifest.json.sig`.

- The private key never enters the repository; CI reads it from the
  `UPDATE_SIGNING_KEY` secret.
- The public key goes into `updates.public_key` (and can be rotated by publishing
  a new release that carries the new key in the manifest notes only after the
  configuration is updated).
- An unsigned release is **refused**. There is no flag that disables
  verification, by design.

Generate a key pair locally:

```bash
python3 -m pip install cryptography
scripts/release/update-sign.py keygen --out keys/
```

The command prints the public key. Store `keys/update-key.pem` in GitHub Secrets
as `UPDATE_SIGNING_KEY` (PEM content) and delete it from disk afterwards.

## Commands

```bash
komaros update --check      # query the source and write update-status.json
komaros update --install    # check + download + verify + install (root)
komaros update --download   # download and verify SHA-256
komaros update --apply      # install (root), health check, rollback on failure
komaros update --rollback   # restore the binaries saved before the last update
```

On Server Edition `sudo komaros update --install` works without extra
environment variables (it detects the enabled `komaros-api.service`, uses
`/etc/komaros/server.toml` and `/var/lib/komaros`). `--apply` performs:

1. re-verify the artifact SHA-256,
2. copy `/usr/bin/komarosd` and `/usr/bin/komaros` to
   `/var/lib/komaros/backups/update-<timestamp>/`,
3. `DEBIAN_FRONTEND=noninteractive apt-get install -y --allow-downgrades <deb>`,
4. restart `komaros.service` on desktop, or on Server Edition restart
   `komaros-api`, both AI engines, both agents, battery manager and hardware
   monitor (the tty1 display unit is left alone so an update from a tty1 login
   shell does not kill that shell),
5. poll `http://127.0.0.1:8080/healthz` (on Server also require the new
   `version` field) for up to 60 seconds,
6. restore the saved binaries and restart again if the health check fails.

`komaros update --rollback` restores the newest backup and repeats the health
check. Every action is appended to `/var/lib/komaros/update-history.jsonl`.

## Timer

`komaros-update.timer` runs `komaros update --check` once a day. Downloading and
installing remain manual unless `auto_install = true`, and even then the
signature, checksum, version and health check are mandatory.

## Panel

The daemon exposes the persisted state at `GET /api/system/updates` (current
version, latest version, channel, notes, whether the signature was verified) and
accepts `POST /api/system/updates/check`. The Server tty1 panel displays the
persisted update status and reminds the administrator to run
`sudo komaros update --install`. Installation is intentionally a CLI action
with `sudo`: the panel/API never install packages by itself.

## Failure handling

- Network errors leave the current installation untouched.
- A checksum mismatch deletes the downloaded file and aborts.
- A signature mismatch aborts before anything is written to the cache.
- A failed installation restores the previous binaries and restarts the service.
- Rollback uses the same health check; a failing rollback is reported, not
  hidden.

## What the updater cannot do

- It cannot update the kernel, GRUB or other Debian OS packages (Server updates
  install the signed `komaros` package; the package postinst refreshes the
  GRUB command line on affected older installs).
- It does not restart the machine.
- It does not bypass a missing public key.
- It does not install a package whose manifest version differs from the release
  tag.
