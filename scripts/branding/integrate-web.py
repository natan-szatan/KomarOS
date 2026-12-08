import re
from pathlib import Path

root = Path(r"E:\teps")
index = (root / "web/index.html").read_text(encoding="utf-8")

# Replace the inline logo SVGs with the generated horizontal vector.
index = re.sub(
    r'<svg class="logo"[\s\S]*?</svg>',
    '<img class="logo" src="/branding/logo/komaros-horizontal.svg" alt="KomarOS" width="220" height="48" decoding="async">',
    index,
)
# Boot mark uses the symbol, not the full wordmark.
index = re.sub(
    r'<svg class="boot-logo"[\s\S]*?</svg>',
    '<img class="boot-logo" src="/branding/logo/komaros-symbol.svg" alt="" width="96" height="96" decoding="async">',
    index,
)
# Favicons + product colour.
index = index.replace(
    '<link rel="icon" href="/assets/logo.svg" type="image/svg+xml">',
    '<link rel="icon" href="/branding/icons/app/32.png" sizes="32x32">\n'
    '  <link rel="icon" href="/branding/icons/app/komaros.svg" type="image/svg+xml">\n'
    '  <link rel="apple-touch-icon" href="/branding/icons/app/128.png">',
)
index = index.replace('<meta name="theme-color" content="#0b0f12">', '<meta name="theme-color" content="#090B10">')
(root / "web/index.html").write_text(index, encoding="utf-8")

css = (root / "web/assets/app.css").read_text(encoding="utf-8")
css += r"""

/* ------------------------------------------------ KomarOS brand integration */
:root {
  --bg: #090B10;
  --bg-elev: #0d1118;
  --panel: #151923;
  --panel-2: #1a202b;
  --panel-3: #1C2330;
  --border: #28313C;
  --border-soft: #1e2732;
  --text: #F4F7FA;
  --muted: #929BAA;
  --mint: #42D9A5;
  --mint-bright: #50E6B5;
  --blue: #62C9C5;
  --cyan: #62C9C5;
  --danger: #FF5268;
  --warn: #E8B75A;
  --ok: #42D9A5;
  --brand-radius: 12px;
}
body {
  background:
    radial-gradient(1000px 520px at 82% -10%, rgba(66, 217, 165, .09), transparent 60%),
    radial-gradient(900px 460px at -10% 110%, rgba(98, 201, 197, .06), transparent 60%),
    var(--bg);
}
.login-screen {
  background-image:
    linear-gradient(90deg, rgba(9, 11, 16, .94) 0%, rgba(9, 11, 16, .72) 52%, rgba(9, 11, 16, .35) 100%),
    url("/branding/login/login-background.png");
  background-size: cover;
  background-position: center;
  background-repeat: no-repeat;
}
.login-card {
  background: rgba(21, 25, 35, .86);
  border: 1px solid var(--border);
  box-shadow: 0 24px 80px rgba(0, 0, 0, .55), 0 0 0 1px rgba(66, 217, 165, .04) inset;
  backdrop-filter: blur(14px);
}
.login-brand .logo, .brand .logo { max-width: 230px; height: auto; }
.boot-logo { width: 92px; height: 92px; filter: drop-shadow(0 0 18px rgba(66, 217, 165, .35)); }
.nav-icon img, .nav-icon-img {
  width: 18px; height: 18px; object-fit: contain;
  opacity: .82; filter: drop-shadow(0 0 4px rgba(66, 217, 165, .25));
}
.nav-link.active .nav-icon img, .nav-link.active .nav-icon-img { opacity: 1; }
.loading::before {
  content: "";
  width: 22px; height: 22px; display: inline-block; margin-right: 8px;
  vertical-align: -5px;
  background: url("/branding/logo/komaros-symbol.svg") center / contain no-repeat;
  animation: komaros-pulse 1.4s ease-in-out infinite;
}
@keyframes komaros-pulse { 0%, 100% { opacity: .45; transform: scale(.94); } 50% { opacity: 1; transform: scale(1.02); } }
.empty::before {
  content: "";
  display: block; width: 96px; height: 64px; margin: 0 auto 10px;
  background: url("/branding/ui/empty-states/empty.png") center / contain no-repeat;
  opacity: .7;
}
"""
(root / "web/assets/app.css").write_text(css, encoding="utf-8")

# Keep the legacy /assets/logo.svg path pointing at the official horizontal mark.
(root / "web/assets/logo.svg").write_text(
    (root / "assets/branding/logo/komaros-horizontal.svg").read_text(encoding="utf-8"),
    encoding="utf-8",
)
print("web branding integrated")
