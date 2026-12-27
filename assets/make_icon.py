"""Draws the MicRouting icon: a microphone made of sound bars. Needs Pillow. Writes icon.png and icon.ico."""
from PIL import Image, ImageDraw, ImageFilter

def draw(n, simple=False):
    s = 1024
    grad = Image.new("RGB", (1, s))
    for y in range(s):
        t = y / s
        grad.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip((150, 124, 255), (74, 46, 190))))
    grad = grad.resize((s, s))
    glow = Image.new("L", (s, s), 0)
    ImageDraw.Draw(glow).ellipse((-200, -420, 900, 480), fill=70)
    grad.paste((205, 190, 255), mask=glow.filter(ImageFilter.GaussianBlur(120)))
    mask = Image.new("L", (s, s), 0)
    pad = 0 if simple else 24
    ImageDraw.Draw(mask).rounded_rectangle((pad, pad, s - pad, s - pad), 230, fill=255)
    art = Image.new("L", (s, s), 0)
    d = ImageDraw.Draw(art)
    # The capsule: bars whose heights follow a microphone's outline.
    bars = [(-1, 150), (0, 235), (1, 150)] if simple else [(-2, 92), (-1, 190), (0, 235), (1, 190), (2, 92)]
    gap, half, cy = (128, 46, 390) if simple else (78, 27, 390)
    for i, h in bars:
        x = s / 2 + i * gap
        d.rounded_rectangle((x - half, cy - h, x + half, cy + h), half, fill=255)
    # Cradle, stem and foot.
    w = 66 if simple else 50
    d.arc((s / 2 - 278, cy - 208, s / 2 + 278, cy + 348), 12, 168, fill=255, width=w)
    d.line((s / 2, cy + 330, s / 2, cy + 440), fill=255, width=w)
    d.rounded_rectangle((s / 2 - 140, cy + 425 - w / 2, s / 2 + 140, cy + 425 + w / 2), w / 2, fill=255)
    out = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    out.paste(grad, mask=mask)
    out.paste((255, 255, 255), mask=art)
    return out.resize((n, n), Image.LANCZOS)

sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
images = [draw(n, n <= 32) for n in sizes]
images[-1].save("icon.png", optimize=True)
images[-1].save("icon.ico", sizes=[(n, n) for n in sizes], append_images=images[:-1])

# Beside the clock while it records: the same icon with a red dot.
def dot(im):
    big = im.resize((512, 512), Image.LANCZOS); d = ImageDraw.Draw(big)
    d.ellipse((270, 270, 512, 512), fill=(16, 14, 24, 255)); d.ellipse((300, 300, 498, 498), fill=(255, 74, 70, 255))
    return big.resize(im.size, Image.LANCZOS)
rec = [dot(im) for im in images[:6]]

# While the mic is muted: a red line through it.
def slash(im):
    big = im.resize((512, 512), Image.LANCZOS); d = ImageDraw.Draw(big)
    for w, c in ((130, (16, 14, 24, 255)), (72, (255, 74, 70, 255))):
        d.line((70, 70, 442, 442), fill=c, width=w)
        for p in (70, 442): d.ellipse((p - w / 2, p - w / 2, p + w / 2, p + w / 2), fill=c)
    return big.resize(im.size, Image.LANCZOS)
mute = [slash(im) for im in images[:6]]
mute[-1].save("icon-mute.ico", sizes=[(n, n) for n in sizes[:6]], append_images=mute[:-1])
rec[-1].save("icon-rec.ico", sizes=[(n, n) for n in sizes[:6]], append_images=rec[:-1])

if __name__ == "__main__":
    import sys
    if len(sys.argv) > 1:
        sheet = Image.new("RGB", (900, 300), (24, 24, 28)); x = 20
        for im in reversed(images): sheet.paste(im, (x, 20), im); x += im.width + 16
        big = draw(32, True).resize((128, 128), Image.NEAREST); sheet.paste(big, (700, 160), big)
        sheet.save(sys.argv[1])
