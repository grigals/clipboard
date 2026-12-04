"""Draws the README pictures and the GIF from the program's own --screenshot mode.

Every picture comes in the light theme (name.png), shown in the README, and the dark
theme (name-dark.png), folded away below it. Only invented clips are shown; the real
history is never opened.
Needs Pillow, NumPy, ffmpeg and `cargo build --release` in app/.
"""
import os
import pathlib
import subprocess
import tempfile

import numpy as np
from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

ROOT = pathlib.Path(__file__).resolve().parent.parent
EXE = ROOT / "app" / "target" / "release" / "PasteHistory.exe"
DOCS = ROOT / "docs"
FONTS = pathlib.Path(os.environ.get("WINDIR", "C:/Windows")) / "Fonts"
tmp = pathlib.Path(tempfile.mkdtemp())


def font(size, bold=False):
    return ImageFont.truetype(str(FONTS / ("seguisb.ttf" if bold else "segoeui.ttf")), size)


def shot(name, *args, scale=1.5):
    path = tmp / f"{name}.png"
    subprocess.run([str(EXE), "--screenshot", str(path), "--scale", str(scale), *args], check=True, timeout=90)
    return Image.open(path).convert("RGBA")


def rounded(img, radius):
    mask = Image.new("L", (img.width * 4, img.height * 4), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, mask.width - 1, mask.height - 1), radius * 4, fill=255)
    out = img.copy()
    out.putalpha(ImageChops.multiply(img.getchannel("A"), mask.resize(img.size, Image.LANCZOS)))
    return out


def fit(img, width, radius=11):
    return rounded(img.resize((width, round(img.height * width / img.width)), Image.LANCZOS), radius)


def wallpaper(w, h):
    """A calm, dark desktop: slate blue with a few soft folds of light."""
    pad = 8
    y, x = np.mgrid[-pad : h + pad, -pad : w + pad].astype(np.float64)
    u, v = x / w, y / h
    base = np.array([17, 22, 38]) + (1 - v)[..., None] * np.array([6, 9, 18])
    light = np.zeros(u.shape)
    for centre, slope, bend, width, power in ((0.95, -0.55, 0.10, 0.30, 0.9), (1.18, -0.62, 0.13, 0.24, 0.7), (0.62, -0.42, 0.08, 0.36, 0.45)):
        d = v - (centre + slope * u + bend * np.sin(u * 4.2 + centre * 3))
        # A crisp upper edge that fades away below gives the look of folded fabric.
        light += power * np.where(d > 0, np.exp(-((d / width) ** 2)), np.exp(-((d / 0.035) ** 2)))
    tint = np.array([34, 54, 104]) * (1 - u)[..., None] + np.array([58, 56, 112]) * u[..., None]
    img = base + light[..., None] * tint * 0.62
    edge = 1 - 0.28 * ((u - 0.5) ** 2 + (v - 0.5) ** 2) * 2
    return Image.fromarray(np.clip(img * edge[..., None], 0, 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(1.5)).crop((pad, pad, pad + w, pad + h)).convert("RGBA")


def place(canvas, img, at, fade=1.0):
    img = img.copy()
    if fade < 1:
        img.putalpha(img.getchannel("A").point(lambda a: round(a * fade)))
    for drop, blur, strength in ((26, 38, 120), (4, 8, 80)):
        mask = Image.new("L", canvas.size, 0)
        mask.paste(img.getchannel("A").point(lambda a: round(a * strength / 255)), (at[0], at[1] + drop))
        shadow = Image.new("RGBA", canvas.size, (3, 5, 14, 255))
        shadow.putalpha(mask.filter(ImageFilter.GaussianBlur(blur)))
        canvas.alpha_composite(shadow)
    canvas.alpha_composite(img, at)


def save(img, name):
    img.convert("RGB").save(DOCS / name, optimize=True)


def framed(img, name, width, size=(1600, 900)):
    canvas = wallpaper(*size)
    win = fit(img, width)
    place(canvas, win, ((size[0] - win.width) // 2, (size[1] - win.height) // 2))
    save(canvas, name)


# ---------------------------------------------------------------- the GIF

SIZE = (1280, 800)
PASTED = [
    "The quarterly report is ready for review. Please add your",
    "comments before Thursday noon so the final version can go",
    "out on time.",
]


# Colours of the made-up mail window: page, title bar, title, icons, labels, text, lines, caret, border.
MAIL = {
    "light": ((251, 251, 253), (240, 242, 247), (28, 32, 44), (96, 102, 118), (110, 116, 132), (24, 28, 38), (222, 225, 233), (60, 110, 240), (208, 212, 222)),
    "dark": ((30, 33, 43), (38, 42, 54), (224, 228, 238), (160, 166, 182), (136, 143, 160), (232, 235, 243), (50, 54, 68), (120, 160, 255), (62, 67, 84)),
}


def editor(lines, caret, theme):
    """A plain, made-up mail window to paste into."""
    page, bar, title, icon, label_ink, ink, rule, caret_ink, border = MAIL[theme]
    k = 2
    w, h = 800, 500
    img = Image.new("RGBA", (w * k, h * k), (*page, 255))
    d = ImageDraw.Draw(img)
    d.rectangle((0, 0, w * k, 44 * k), fill=(*bar, 255))
    d.text((20 * k, 22 * k), "New message", font=font(14 * k, True), fill=title, anchor="lm")
    for i in range(3):
        cx, cy, r = (w - 122 + i * 46) * k, 22 * k, 5 * k
        if i == 0:
            d.line((cx - r, cy, cx + r, cy), fill=icon, width=k)
        elif i == 1:
            d.rectangle((cx - r, cy - r, cx + r, cy + r), outline=icon, width=k)
        else:
            d.line((cx - r, cy - r, cx + r, cy + r), fill=icon, width=k)
            d.line((cx - r, cy + r, cx + r, cy - r), fill=icon, width=k)
    for i, (label, value) in enumerate((("To", "The whole team"), ("Subject", "Report"))):
        y = (70 + i * 40) * k
        d.text((24 * k, y), label, font=font(14 * k), fill=label_ink, anchor="lm")
        d.text((96 * k, y), value, font=font(14 * k), fill=ink, anchor="lm")
        d.line((24 * k, y + 20 * k, (w - 24) * k, y + 20 * k), fill=rule, width=k)
    y = 168 * k
    for line in lines:
        d.text((24 * k, y), line, font=font(16 * k), fill=ink, anchor="lm")
        y += 28 * k
    if caret:
        x = 24 * k + d.textlength(lines[-1], font=font(16 * k)) + 2 * k
        d.line((x, y - 38 * k, x, y - 18 * k), fill=caret_ink, width=k)
    d.rounded_rectangle((0, 0, w * k - 1, h * k - 1), 11 * k, outline=(*border, 255), width=k)
    return fit(img, w)


def keycaps(canvas, keys, caption):
    """Keys along the bottom; `keys` is a list of (name, pressed)."""
    k = 2
    sizes = [max(52, 30 + round(font(18 * k, True).getlength(n) / k)) for n, _ in keys]
    gap = 12
    w = sum(sizes) + gap * (len(keys) - 1)
    layer = Image.new("RGBA", (SIZE[0] * k, 104 * k), (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    x = (SIZE[0] - w) / 2
    for (name, down), kw in zip(keys, sizes):
        y = 8 if down else 3
        face, edge, ink = ((91, 140, 255), (54, 92, 190), (255, 255, 255)) if down else ((52, 58, 76), (28, 31, 43), (214, 220, 234))
        d.rounded_rectangle((x * k, 8 * k, (x + kw) * k, 60 * k), 11 * k, fill=edge)
        d.rounded_rectangle((x * k, y * k, (x + kw) * k, (y + 47) * k), 11 * k, fill=face)
        d.text(((x + kw / 2) * k, (y + 23) * k), name, font=font(18 * k, True), fill=ink, anchor="mm")
        x += kw + gap
    d.text((SIZE[0] / 2 * k, 84 * k), caption, font=font(16 * k), fill=(190, 198, 218), anchor="mm")
    canvas.alpha_composite(layer.resize((SIZE[0], 104), Image.LANCZOS), (0, 680))


def movie(theme):
    word = "report"
    flags = THEMES[theme]
    pops = [rounded(shot(f"q{theme}{i}", "--view", "popup", "--type", word[:i], *flags, scale=1), 10) for i in range(len(word) + 1)]
    back = wallpaper(*SIZE)
    frames = []

    def add(ms, lines, caret=True, pop=None, fade=1.0, keys=(), caption=""):
        c = back.copy()
        place(c, editor(lines, caret, theme), (90, 60))
        if pop is not None:
            place(c, pops[pop], (420, 130 + round(14 * (1 - fade))), fade)
        if keys:
            keycaps(c, keys, caption)
        frames.append((c.convert("RGB"), ms))

    start = ["Hi all,", "", ""]
    add(900, start)
    combo = ["Ctrl", "Shift", "V"]
    for n in range(4):
        add(240 if n < 3 else 420, start, keys=[(key, i < n) for i, key in enumerate(combo)], caption="Open your history")
    for fade in (0.35, 0.7, 1.0):
        add(60, start, pop=0, fade=fade, keys=[(key, True) for key in combo], caption="Open your history")
    add(900, start, pop=0, keys=[(key, False) for key in combo], caption="Open your history")
    for n in range(1, len(word) + 1):
        typed = [(ch.upper(), i == n - 1) for i, ch in enumerate(word[:n])]
        add(210, start, pop=n, keys=typed, caption="Type to search")
    n = len(word)
    add(1300, start, pop=n, keys=[(ch.upper(), False) for ch in word], caption="Type to search")
    add(350, start, pop=n, keys=[("Enter", False)], caption="Paste")
    add(350, start, pop=n, keys=[("Enter", True)], caption="Paste")
    for fade in (0.6, 0.25):
        add(60, start, pop=n, fade=fade, keys=[("Enter", True)], caption="Paste")
    done = ["Hi all,", "", *PASTED]
    add(500, done, keys=[("Enter", True)], caption="Pasted")
    add(2600, done, keys=[("Enter", False)], caption="Pasted")

    listing = []
    for i, (img, ms) in enumerate(frames):
        img.save(tmp / f"f{theme}{i:03}.png")
        listing += [f"file 'f{theme}{i:03}.png'", f"duration {ms / 1000}"]
    listing.append(f"file 'f{theme}{len(frames) - 1:03}.png'")
    (tmp / "list.txt").write_text("\n".join(listing))
    quiet = ["ffmpeg", "-y", "-loglevel", "error"]
    source = ["-f", "concat", "-safe", "0", "-i", "list.txt"]
    subprocess.run([*quiet, *source, "-vf", "palettegen=max_colors=255:stats_mode=full:reserve_transparent=1", "pal.png"], cwd=tmp, check=True)
    subprocess.run([*quiet, *source, "-i", "pal.png", "-lavfi", "fps=25[a];[a]mpdecimate=hi=1:lo=1:frac=0[b];[b][1:v]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle", "-fps_mode", "vfr", "-loop", "0", "-final_delay", "260", str(DOCS / named("demo.gif", theme))], cwd=tmp, check=True)


# The program's flags for each theme; the README shows light and folds dark away.
THEMES = {"light": ["--light"], "dark": []}


def named(name, theme):
    """popup.png in the light theme, popup-dark.png in the dark one."""
    stem, dot, ext = name.rpartition(".")
    return name if theme == "light" else f"{stem}-{theme}{dot}{ext}"


def stills(theme):
    flags = THEMES[theme]

    def take(name, *args):
        return shot(f"{theme}-{name}", *args, *flags)

    framed(take("popup", "--view", "popup"), named("popup.png", theme), 860)
    framed(take("image", "--view", "library", "--page", "image"), named("library.png", theme), 1040)
    framed(take("compact", "--view", "library", "--page", "image", "--compact", "--narrow"), named("compact.png", theme), 1040)
    framed(take("appearance", "--view", "settings", "--page", "appearance"), named("appearance.png", theme), 1040)
    framed(take("categories", "--view", "settings", "--page", "categories"), named("categories.png", theme), 1040)
    near = take("incognito", "--view", "library", "--hover", "80,652")
    near = near.crop((0, round(470 * 1.5), round(592 * 1.5), near.height))
    framed(near, named("incognito.png", theme), 880, (1600, 720))


def themes():
    """Both themes side by side, the one picture that shows them together."""
    canvas = wallpaper(1600, 900)
    light, dark = (fit(shot("t" + a, "--view", "library", *a.split()), 960) for a in ("--light", ""))
    place(canvas, light, (120, 80))
    place(canvas, dark, (520, 200))
    save(canvas, "themes.png")


if __name__ == "__main__":
    DOCS.mkdir(exist_ok=True)
    for theme in THEMES:
        stills(theme)
        movie(theme)
    themes()
