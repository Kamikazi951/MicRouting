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
# Set by the plugin itself: the icons of MicRouting's presets and voices, each also as it looks while in use.
PRESETS = dict(zip("game headset music mic call friends live video film party night coffee work study home robot ghost bolt star heart".split(), "E26E E584 E340 E326 E3BA E68E E0F2 E4DA E8C2 E81A E330 E1C2 E0EE E0E6 E2C2 E762 E62A E2DE E46A E2A8".split()))
VOICES = dict(zip("normal deep monster high chipmunk robot alien radio echo".split(), "E4C2 E03E E62A E08E E76C E762 E652 E77E E7AE".split()))
GREEN, AMBER = (105, 214, 140, 255), (255, 196, 92, 255)
def key(name, icon, colour, back): glyph(144, icon, colour, 0.5, back).quantize(48).save(out / f"{name}.png", optimize=True)
for kind, icons in ("p", PRESETS), ("v", VOICES):
    for name, code in icons.items(): key(f"{kind}-{name}", chr(int(code, 16)), PURPLE, DARK); key(f"{kind}-{name}-on", chr(int(code, 16)), DARK, PURPLE)
key("private", chr(0xE308), DARK, GREEN); key("real-mic", MIC, DARK, AMBER)
WHITE = (255, 255, 255, 255)
for name, icon in [("mute", MIC), ("record", RECORD), ("save-last", BACK), ("preset", STACK), ("voice", MASK), ("sound", NOTES), ("stop-sounds", STOP)]: both(f"a-{name}", 20, icon, WHITE, 0.95)
both("category", 28, MIC, WHITE, 0.95)
logo = Image.open(out.parent.parent.parent / "assets" / "icon.png").convert("RGBA")
for name, size in [("plugin", 256), ("plugin@2x", 512)]: logo.resize((size, size), Image.LANCZOS).save(out / f"{name}.png", optimize=True)
