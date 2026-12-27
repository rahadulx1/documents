# /// script
# dependencies = ["pillow"]
# ///
"""Draws Documents's icon into assets/icon: a rounded square holding a page with a folded corner,
lines of text and one of them highlighted. Run with `uv run tools/bundle/make_icon.py`."""
from PIL import Image, ImageDraw, ImageFilter

K = 4
S = 1024 * K
p = lambda *v: tuple(round(x * K) for x in v)

img = Image.new("RGBA", (S, S))
mask = Image.new("L", (S, S))
ImageDraw.Draw(mask).rounded_rectangle(p(100, 100, 924, 924), 185 * K, fill=255)
shadow = Image.new("L", (S, S))
ImageDraw.Draw(shadow).rounded_rectangle(p(100, 112, 924, 936), 185 * K, fill=70)
img.paste((0, 0, 0, 255), (0, 0), shadow.filter(ImageFilter.GaussianBlur(14 * K)))
top, bottom = (20, 150, 160), (10, 70, 110)
body = Image.new("RGB", (1, S))
for y in range(S):
    body.putpixel((0, y), tuple(round(a + (b - a) * y / S) for a, b in zip(top, bottom)))
img.paste(body.resize((S, S)), (0, 0), mask)
d = ImageDraw.Draw(img)
d.polygon([p(300, 220), p(590, 220), p(724, 354), p(724, 804), p(300, 804)], fill=(250, 252, 253, 255))
d.polygon([p(590, 220), p(724, 354), p(590, 354)], fill=(178, 214, 220, 255))
d.rounded_rectangle(p(344, 486, 680, 558), 14 * K, fill=(255, 205, 70, 255))
for y, right in ((410, 540), (508, 664), (606, 680), (704, 600)):
    d.rounded_rectangle(p(360, y, right, y + 28), 14 * K, fill=(16, 92, 124, 255))
img = img.resize((1024, 1024), Image.LANCZOS)
img.save("assets/icon/documents-1024.png")
img.crop((90, 90, 934, 934)).save("assets/icon/documents.ico", sizes=[(n, n) for n in (16, 20, 24, 32, 40, 48, 64, 128, 256)])
