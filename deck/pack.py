"""Puts the built plugin into one file that Stream Deck and OpenDeck both open: python deck/pack.py. Run "cargo build --release" in this folder first."""
import json, pathlib, re, zipfile
here = pathlib.Path(__file__).parent
version = re.search(r'^version = "(.+?)"', (here.parent / "Cargo.toml").read_text("utf8"), re.M)[1]
manifest = json.loads((here / "plugin/manifest.json").read_text("utf8"))
manifest["Version"] = version + ".0" # Stream Deck refuses a plugin whose version did not go up
files = {p.relative_to(here / "plugin").as_posix(): p.read_bytes() for p in sorted((here / "plugin").rglob("*")) if p.is_file()}
files |= {"manifest.json": json.dumps(manifest, indent=2).encode(), manifest["CodePathWin"]: (here / "target/release" / manifest["CodePathWin"]).read_bytes(), "LICENSE.txt": (here.parent / "LICENSE").read_bytes()}
for a in manifest["Actions"]:
    for image in [a["Icon"], manifest["Icon"], manifest["CategoryIcon"], *(s["Image"] for s in a["States"])]: assert {image + ".png", image + "@2x.png"} <= files.keys(), image
    assert a.get("PropertyInspectorPath", "manifest.json") in files
out = here / "target/MicRouting.streamDeckPlugin"
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    for name, data in files.items(): z.writestr(f'{manifest["UUID"]}.sdPlugin/{name}', data)
print(out, manifest["Version"], f"{out.stat().st_size // 1024} KB")
