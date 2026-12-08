# Security policy

## Supported versions

| Version | Supported |
| --- | --- |
| 0.1.x | yes |
| older snapshots | no |

## Reporting a vulnerability

Please do not open a public issue for a security problem. Report it privately
through GitHub Security Advisories ("Report a vulnerability" in the repository's
Security tab) or by contacting the maintainer listed on the profile. Include:

- affected version or commit,
- a description of the impact,
- reproduction steps,
- whether the issue is already public.

You will get an acknowledgement, an assessment and a coordinated disclosure
date. Do not test against systems you do not own.

## Security model

- The daemon binds to `127.0.0.1` by default and requires authentication.
- Passwords use Argon2id; API tokens are stored hashed; backend keys are
  encrypted at rest.
- Tools marked `ROOT` require an explicit confirmation token and are audited.
- The full-system installer refuses the running-system disk, shows the complete
  plan before writing and requires an exact `WIPE-<device>` token.
- Updates are only accepted from a signed manifest (Ed25519). SHA-256 alone is
  never treated as sufficient.
- Secure Boot is not supported by the current images; the kernel and modules are
  unsigned.

## Known limitations

- The live medium runs with passwordless sudo (physical access to a live system
  is already root-equivalent, but do not boot untrusted images).
- The test ISO can open a root serial console when `komaros.test=1` is on the
  kernel command line. Release images do not include that parameter.
- Disk encryption (LUKS) is not implemented in this version.
