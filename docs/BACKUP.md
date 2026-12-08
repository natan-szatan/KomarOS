# Backup and restore

Backups are ZIP archives with a manifest of per-file SHA-256 hashes.

## What is included

- `komaros.toml`
- `komaros.db` plus `-wal`/`-shm` (SQLite WAL state)
- `secrets.enc` and `secrets.key` (so the daemon can decrypt after restore)
- `skills/`, `plugins/`, `workspace/`
- `models/` only when explicitly requested (`include_models` / `--models`)

Model files are excluded by default: they are large and usually reproducible.

## Create

```bash
komaros backup                 # API call, configuration only
komaros backup --models        # include weights
```

or `POST /api/system/backup` with `{"include_models":false,"destination":null}`.
The default destination is `backups/komaros-<timestamp>.zip`.

Archive layout:

```
manifest.json          format_version, created_at, product_version, files[]
komaros.toml
komaros.db
...
```

## Restore

```bash
komaros restore /path/backup.zip --yes
```

or `POST /api/system/restore` with `{"path":"…","confirm":true}`
(`confirmation: "RESTORE-KOMAROS"` is also accepted).

Before writing, the daemon:

1. Reads and validates the manifest (format version 1).
2. Copies the current config/db/secrets to `backups/pre-restore-<timestamp>/`.
3. Verifies every archive entry against its manifest hash.
4. Rejects entries with absolute or `../` paths.
5. Writes only files listed in the manifest.

Restart `komarosd` afterwards: SQLite connections and the in-memory config are
replaced on disk, not hot-reloaded.

## Automatic backups

The update feed/manager never deletes user data. Schedule backups with cron or a
systemd timer, for example:

```cron
0 3 * * * curl -s -X POST -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' -d '{}' http://127.0.0.1:8080/api/system/backup
```

## Retention

`updates.keep_backups` is advisory for external scripts; the daemon does not
delete backups on its own. `Store::prune(audit_retention_days)` removes old audit,
usage and search-cache rows only.

## Verification

`cargo test -p komaros-sys backup` covers round-trip, checksum mismatch, missing
manifest, corrupt archive, and the refusal without a token.
