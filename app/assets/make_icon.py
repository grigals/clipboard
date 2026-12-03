# Draws assets/icon.png and assets/icon.ico (run from the assets folder; needs Pillow).
from PIL import Image, ImageDraw

S = 1024


def grad(size, a, b):
    w, h = size
    g = Image.new("RGB", (2, 2))
    g.putdata([a, tuple((x + y) // 2 for x, y in zip(a, b)), tuple((x + y) // 2 for x, y in zip(a, b)), b])
    return g.resize((w, h), Image.BILINEAR).convert("RGBA")


def sheet(box, radius, fill, alpha):
    w, h = box[2] - box[0], box[3] - box[1]
    m = Image.new("L", (w, h), 0)
    ImageDraw.Draw(m).rounded_rectangle((0, 0, w - 1, h - 1), radius, fill=alpha)
    fill = fill.resize((w, h))
    layer = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    layer.paste(fill, box[:2], m)
    return layer


img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
img.alpha_composite(sheet((320, 60, 940, 780), 170, grad((64, 64), (196, 110, 255), (116, 92, 246)), 215))
img.alpha_composite(sheet((84, 250, 704, 970), 170, grad((64, 64), (112, 164, 255), (60, 104, 236)), 246))
d = ImageDraw.Draw(img)
d.rounded_rectangle((84, 250, 703, 969), 170, outline=(255, 255, 255, 120), width=14)
for i, w in enumerate((330, 390, 230)):
    y = 440 + i * 150
    d.rounded_rectangle((200, y, 200 + w, y + 64), 32, fill=(255, 255, 255, 245))
img.resize((256, 256), Image.LANCZOS).save("icon.png")
img.resize((256, 256), Image.LANCZOS).save("icon.ico", sizes=[(n, n) for n in (16, 20, 24, 32, 40, 48, 64, 128, 256)])
