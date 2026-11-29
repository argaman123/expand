"""Writes design/icons/*.svg: the app icon at its three sizes, Windows' grey tray icon and the Mac's
menu-bar templates. Then run scripts/render-icons.sh.

The app icon (the owner's pick, 2026-11-29): the split tile, the PC's graphite on the left and the
app's indigo wall with its blue and violet light on the right, a thin light on the seam, and Bibata
Modern's pointer (white, black outline) centred on it, large
(the owner picked size 2 of 4, 2026-11-29), its outline kept at the original's weight. Bibata Cursor is by Abdulkaiz Khatri
(github.com/ful1e5/Bibata_Cursor), GPL-3.0 like Expand; its pointer's path is used as drawn.
"""
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "design" / "icons"

# Bibata Modern's left_ptr.svg (256 grid), drawn with a 17-unit outline. With the outline its box is
# x 37-219.5, y 13-243, so its centre is (128.2, 128).
PTR = (
    "M201.163 133.54L201.149 133.528L201.134 133.515L91.6855 36.4935C86.5144 31.7659 81.4269 27.9549 76.5421 25.525"
    "C71.7671 23.1497 66.0861 21.5569 60.4133 23.1213C54.3118 24.8039 50.4875 29.4674 48.3639 34.759C46.3122 39.8715 "
    "45.4999 46.2787 45.4999 53.5383L45.4999 200.431V200.493L45.5008 200.555C45.6218 208.862 50.4279 217.843 55.9963 "
    "223.894C58.8934 227.043 62.5163 229.986 66.6704 231.742C70.9172 233.537 76.217 234.254 81.4691 231.884C85.7536 "
    "229.951 89.6754 226.055 92.8565 222.651C94.6841 220.695 96.8336 218.252 99.0355 215.749C100.71 213.847 102.414 "
    "211.91 104.03 210.126C112.189 201.122 121.346 192.286 132.161 187.407C143.013 182.511 155.809 181.375 167.963 "
    "181.146C170.959 181.089 173.85 181.087 176.65 181.085H176.663H176.686C179.447 181.083 182.164 181.081 184.662 "
    "181.019C189.231 180.906 194.643 180.609 198.777 178.88C208.711 174.723 210.972 163.838 210.753 156.445C210.521 "
    "148.596 207.57 139.272 201.163 133.54Z"
)
PCX, PCY = 128.2, 128.0


def pointer(cx, cy, s, fill="#fff", outline="#000", width=17):
    return (
        f'<g transform="translate({cx - PCX * s:.2f} {cy - PCY * s:.2f}) scale({s:.4f})">'
        f'<path d="{PTR}" fill="{fill}" stroke="{outline}" stroke-width="{width}" stroke-linejoin="round"/></g>'
    )


def tile(x, y, size, rx, left=("#2c2d35", "#1b1c22"), grey=False):
    """The split tile on the box (x, y, size): its defs and its body."""
    k = size / 824
    f = lambda v: f"{v:.2f}"
    half = x + size / 2
    seam = 16 * k
    defs = (
        f'<linearGradient id="gl" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{left[0]}"/>'
        f'<stop offset="1" stop-color="{left[1]}"/></linearGradient>\n'
        '    <radialGradient id="bb" cx=".25" cy=".2" r=".9"><stop offset="0" stop-color="#6a8cff" stop-opacity=".95"/>'
        '<stop offset=".55" stop-color="#6a8cff" stop-opacity=".3"/><stop offset="1" stop-color="#6a8cff" stop-opacity="0"/></radialGradient>\n'
        '    <radialGradient id="bv" cx=".8" cy=".9" r=".8"><stop offset="0" stop-color="#8a5cf0" stop-opacity=".9"/>'
        '<stop offset="1" stop-color="#8a5cf0" stop-opacity="0"/></radialGradient>\n'
        '    <linearGradient id="wash" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#7fd8ff" stop-opacity=".7"/>'
        '<stop offset=".35" stop-color="#7fd8ff" stop-opacity=".18"/><stop offset="1" stop-color="#7fd8ff" stop-opacity="0"/></linearGradient>\n'
        '    <linearGradient id="line" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#9fe4ff"/>'
        '<stop offset=".6" stop-color="#7aa8ff"/><stop offset="1" stop-color="#a77bff"/></linearGradient>\n'
        f'    <clipPath id="sq"><rect x="{f(x)}" y="{f(y)}" width="{f(size)}" height="{f(size)}" rx="{f(rx)}"/></clipPath>'
    )
    r = lambda fill, w=size / 2, x0=half: f'<rect x="{f(x0)}" y="{f(y)}" width="{f(w)}" height="{f(size)}" fill="{fill}"/>'
    if grey:
        right = r("#5f6270") + r("#9a9dab", seam, half - seam / 2)
    else:
        right = r("#3d3399") + r("url(#bb)") + r("url(#bv)") + r("url(#wash)", 150 * k) + r("url(#line)", seam, half - seam / 2)
    body = f'<g clip-path="url(#sq)">{r("url(#gl)", size / 2, x)}{right}</g>'
    return defs, body


def write(name, comment, svg):
    (OUT / name).write_text(f"<!-- {comment} -->\n{svg}\n", encoding="utf-8", newline="\n")


GEN = "Written by scripts/make-icon-svgs.py (the pointer is Bibata Modern's, GPL-3.0)."

# The Mac's app icon: Apple's 1024 grid (an 824 tile, 100 margin) with the soft tile shadow.
d, b = tile(100, 100, 824, 185)
write("icon.svg", "Expand's app icon on Apple's 1024 grid. " + GEN, f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">
  <defs>
    <filter id="drop" x="-10%" y="-10%" width="120%" height="125%">
      <feGaussianBlur in="SourceAlpha" stdDeviation="13"/><feOffset dy="10" result="s"/>
      <feFlood flood-color="#000" flood-opacity=".3"/><feComposite in2="s" operator="in"/>
      <feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge>
    </filter>
    {d}
  </defs>
  <rect x="100" y="100" width="824" height="824" rx="185" fill="#000" filter="url(#drop)"/>
  {b}
  {pointer(512, 512, 2.0, width=13.6)}
</svg>""")

# Windows, 48 px and up: the same drawing on a tile filling the square, with no shadow round it.
d, b = tile(40, 40, 944, 212)
write("icon-windows.svg", "Expand's app icon for Windows at 48 px and up. " + GEN, f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">
  <defs>
    {d}
  </defs>
  {b}
  {pointer(512, 512, 2.0 * 944 / 824, width=13.6)}
</svg>""")

# 16 to 40 px: full bleed on a 32 grid; the graphite a little lighter so its edge holds on a dark
# taskbar, and the pointer a little bigger.
SMALL_LEFT = ("#3c3d48", "#272831")
d, b = tile(0, 0, 32, 7, left=SMALL_LEFT)
write("icon-small.svg", "Expand's app icon for 16-40 px (tray, title bars, the .ico's small sizes). " + GEN, f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32" width="32" height="32">
  <defs>
    {d}
  </defs>
  {b}
  {pointer(16, 16, 0.105, width=16.2)}
</svg>""")

# Windows' tray while sharing is off: the small icon in greys.
d, b = tile(0, 0, 32, 7, left=SMALL_LEFT, grey=True)
write("tray-idle.svg", "Expand's tray icon on Windows while sharing is off. " + GEN, f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32" width="32" height="32">
  <defs>
    {d}
  </defs>
  {b}
  {pointer(16, 16, 0.105, width=16.2)}
</svg>""")


def template(n, sharing):
    """The Mac's menu-bar template (black on transparent; the system tints it): the tile's outline,
    its right half filled while sharing is on, the pointer solid with a clear gap round it."""
    s = n / 36
    ps = 0.078 * s
    tx, ty = 18.5 * s - PCX * ps, 18.5 * s - PCY * ps
    g = f'translate({tx:.3f} {ty:.3f}) scale({ps:.4f})'
    gap = 17 + 2 * (3.5 * s) / ps
    half = ""
    if sharing:
        half = (f'<path d="M{18*s:g} {2*s:g} H{25.5*s:g} A{8.5*s:g} {8.5*s:g} 0 0 1 {34*s:g} {10.5*s:g} '
                f'V{25.5*s:g} A{8.5*s:g} {8.5*s:g} 0 0 1 {25.5*s:g} {34*s:g} H{18*s:g} Z"/>')
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {n} {n}" width="{n}" height="{n}">
  <defs><mask id="m"><rect width="{n}" height="{n}" fill="#fff"/><g transform="{g}"><path d="{PTR}" fill="#000" stroke="#000" stroke-width="{gap:.1f}" stroke-linejoin="round"/></g></mask></defs>
  <g mask="url(#m)">
    <rect x="{3.5*s:g}" y="{3.5*s:g}" width="{29*s:g}" height="{29*s:g}" rx="{7*s:g}" fill="none" stroke="#000" stroke-width="{max(1, 3*s):g}"/>
    {half}
  </g>
  <g transform="{g}"><path d="{PTR}" fill="#000" stroke="#000" stroke-width="17" stroke-linejoin="round"/></g>
</svg>"""


NOTE = "The Mac's menu-bar icon, a template image. " + GEN
write("tray-template.svg", NOTE + " 36 px = 18 pt at 2x, sharing on.", template(36, True))
write("tray-template-idle.svg", NOTE + " 36 px, sharing off.", template(36, False))
write("tray-template-1x.svg", NOTE + " 18 px, sharing on.", template(18, True))
write("tray-template-1x-idle.svg", NOTE + " 18 px, sharing off.", template(18, False))
print("wrote", ", ".join(sorted(p.name for p in OUT.glob("*.svg"))))
