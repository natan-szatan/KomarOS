# Changelog

All notable changes to KomarOS are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
semantic versioning once a stable release exists.

## [Unreleased]

### Added

- Linux distribution pipeline: Debian 12 live-build images (`Live` and
  `Installer`), Calamares configuration and branding, Plymouth and GRUB themes.
- `CONTRIBUTORS.md`, which records the maintainer and the AI pair engineer that
  worked on the distribution pipeline under the maintainer's direction.
- Debian packages: `komaros` (daemon, CLI, panel, services) and
  `komaros-installer` (full-system installer), plus an AppImage build path.
- GitHub Releases update source with Ed25519-signed `update-manifest.json`,
  `komaros update --download/--apply/--rollback` and a health check with
  automatic rollback.
- First-boot setup, terminal MOTD and `komaros doctor` diagnostics.
- Branding: logo family, application and module icons, wallpapers, boot splash,
  installer artwork, web panel integration.

### Changed

- The updater refuses GitHub releases that are not signed; there is no bypass
  switch.
- Installer finalisation removes the live account, its passwordless sudo rule and
  the live autologin before the installed system boots.

### Security

- Update manifests are verified with Ed25519 before any download is installed.
- Full-system installs require an explicit confirmation token and refuse the
  running-system disk.

## [0.1.0] - 2026-12-08

### Added

- Initial public snapshot: local AI daemon, OpenAI-compatible API, agents, code
  intelligence, permissioned tools, web panel, CLI and Windows/Linux packaging.
