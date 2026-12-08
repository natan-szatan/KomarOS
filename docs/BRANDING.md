# Branding report

## 1. Graphics found

| Location | Result |
| --- | --- |
| `E:\teps` (including `assets/`, `web/`) | only the previous inline `web/assets/logo.svg`; no supplied raster originals |
| `%APPDATA%\KomarOS`, `Downloads`, `Desktop`, `Pictures`, temp/OpenCode attachment dirs | no KomarOS artwork files, only unrelated projects/screenshots |
| Chat attachments | visible in the conversation, but the bytes were not persisted to the workspace |

Because the supplied images were not present as files, they could not be copied
pixel-for-pixel. The artwork was reconstructed as production vector primitives
from the visual reference (circuit mascot, wide traces, mint/cyan line art,
graphite background). No random or unrelated artwork was substituted, and no
AI-generated text was used as a logo. The reconstruction is documented in
`scripts/branding/generate-assets.py` and is reproducible.

## 2. Generated assets

`assets/branding/` contains 63 validated files:

- `logo/`: symbol, horizontal, full, wordmark, transparent (PNG + SVG).
- `icons/app/`: 16, 32, 48, 64, 128, 256, 512, 1024 PNG, `komaros.ico`,
  `komaros.svg`.
- `icons/modules/`: 12 modules × SVG/PNG/96px (ai-models, agents, code, terminal,
  hardware, security, network, storage, power, settings, plugins, installer).
- `desktop/`: 4K/default, 1920, minimal wallpapers.
- `boot/`: boot background, logo, Plymouth logo/progress graphics.
- `installer/`: background, logo, welcome.
- `login/`: login background.
- `ui/`: dashboard hero, loader, three empty-state illustrations.
- `branding.toml`: the manifest used by the validator and packaging.

`source/generated-assets/komaros-full.png` records the generated reference
board. There is intentionally no `source/original-logo.png`, because no original
file was available.

## 3. Integrated components

| Component | Integration |
| --- | --- |
| Web login | `/branding/login/login-background.png`, horizontal logo, new palette |
| Dashboard | brand logo, module icons, mint accents, real data |
| Favicon | 32px PNG, SVG, Apple touch icon |
| 12 module icons | sidebar/nav mapping in `web/assets/app.js` |
| Panel assets | embedded by `komaros-server/build.rs` under `/branding/...` |
| Calamares | branding.desc, stylesheet, logo/icon/background/welcome |
| Plymouth | `packaging/plymouth/komaros` theme + progress bar |
| GRUB | `packaging/grub/theme.txt` + background |
| LightDM | greeter background |
| XFCE | wallpaper XML |
| Desktop entries | Control Center, Install, AI Manager, Terminal, Diagnostics |
| Terminal | real-state MOTD script + `komaros motd` |
| First boot | branded terminal banner (TUI), no fake graphics |
| Windows EXE | icon + version resources applied with rcedit, verified |
| ISO | files staged by `packaging/iso/build-iso.sh`; image not built here |

## 4. Modified files (main)

- `scripts/branding/generate-assets.py`, `validate-assets.py`, `integrate-web.py`,
  `apply-windows-icons.ps1`
- `web/index.html`, `web/assets/app.css`, `web/assets/app.js`,
  `web/assets/logo.svg`
- `crates/komaros-server/build.rs`
- `packaging/calamares/branding/komaros/*`, `packaging/plymouth/komaros/*`,
  `packaging/grub/*`, `packaging/desktop/*`, `packaging/etc/komaros.toml`
- `crates/komaros-core/src/paths.rs`, `crates/komaros-cli/src/firstboot.rs`,
  `crates/komaros-cli/src/main.rs`
- `packaging/systemd/*`, `packaging/debian/build-deb.sh`,
  `packaging/linux/install.sh`, `packaging/iso/build-iso.sh`
- `docs/*` (installation, live, build, partitioning, boot, drivers, first boot,
  recovery, installer security, test report, this file)

## 5. Validation results

```
python scripts/branding/validate-assets.py
checked 63 assets
branding manifest, raster assets and SVG sources are valid
```

Checks include: manifest keys, missing files, PNG/ICO validity, minimum
dimensions, exact app-icon sizes, SVG well-formedness, module variants, colours
in `#RRGGBB`, server build embedding, and panel references.

## 6. Browser verification

Chromium (OpenCode browser) against the real daemon:

- login page shows the branded background and logo;
- login succeeds with the real API;
- dashboard shows measured host/CPU/RAM/GPU/temperature values;
- all module icons return HTTP 200 and load (`naturalWidth = 512`);
- favicon links resolve;
- no console errors after authentication (one 401 before login is expected).

## 7. EXE icon

`komarosd.exe`, `komaros.exe`, `komaros-installer.exe`: rcedit applied the ICO and
product/version strings; `ExtractAssociatedIcon` returned a 32×32 icon for each.
Windows Explorer may show the cached old icon until sign-out (`ie4uinit.exe
-show` refreshes the cache).

## 8. ISO branding

The live-build pipeline copies Calamares settings/branding, Plymouth, GRUB,
wallpapers, desktop entries, icons and the package into the squashfs, and the
validator checks their presence. **No ISO was built in this environment**, so the
actual boot appearance (GRUB menu, Plymouth, Calamares, login wallpaper) is not
claimed as tested. See `TEST_REPORT.md`.

## 9. Missing / not claimed

- Original supplied raster files (not persisted in the workspace).
- Windows GUI application (the project ships a daemon/CLI, not a windowed app).
- PWA manifest/service worker (the panel works in a browser, not offline-installed
  as a PWA).
- Runtime screenshots of Plymouth, GRUB and Calamares.
- Signing (GPG/Secure Boot).
