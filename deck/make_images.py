"""Draws the plugin's pictures. Needs Pillow and the Phosphor icon font: python make_images.py path/to/Phosphor.ttf"""
import sys, pathlib
from PIL import Image, ImageDraw, ImageFont
out = pathlib.Path(__file__).parent / "plugin" / "imgs"
MIC, MUTED, RECORD, STACK, MASK, NOTES, STOP, BACK = (chr(int(c, 16)) for c in "E326 E328 E3EE E466 E9F4 E340 E46C E1A0".split())
def glyph(size, icon, colour, scale, back=None):
    n = 576
    im = Image.new("RGBA", (n, n), back or (0, 0, 0, 0))
    ImageDraw.Draw(im).text((n / 2, n * (0.44 if back else 0.5)), icon, font=ImageFont.truetype(sys.argv[1], int(n * scale)), fill=colour, anchor="mm")
    return im.resize((size, size), Image.LANCZOS)
def both(name, size, *a):
    glyph(size, *a).save(out / f"{name}.png", optimize=True); glyph(size * 2, *a).save(out / f"{name}@2x.png", optimize=True)
DARK, LIGHT, PURPLE, RED = (15, 14, 20, 255), (238, 238, 242, 255), (163, 150, 255, 255), (255, 104, 100, 255)
for name, icon, colour, back in [("mic", MIC, PURPLE, DARK), ("muted", MUTED, DARK, RED), ("record", RECORD, LIGHT, DARK), ("clip", BACK, PURPLE, DARK), ("recording", RECORD, DARK, RED), ("preset", STACK, PURPLE, DARK), ("voice", MASK, PURPLE, DARK), ("voice-on", MASK, DARK, PURPLE), ("sound", NOTES, PURPLE, DARK), ("stop", STOP, LIGHT, DARK)]: both(name, 72, icon, colour, 0.5, back)
WHITE = (255, 255, 255, 255)
for name, icon in [("mute", MIC), ("record", RECORD), ("save-last", BACK), ("preset", STACK), ("voice", MASK), ("sound", NOTES), ("stop-sounds", STOP)]: both(f"a-{name}", 20, icon, WHITE, 0.95)
both("category", 28, MIC, WHITE, 0.95)
logo = Image.open(out.parent.parent.parent / "assets" / "icon.png").convert("RGBA")
for name, size in [("plugin", 256), ("plugin@2x", 512)]: logo.resize((size, size), Image.LANCZOS).save(out / f"{name}.png", optimize=True)
