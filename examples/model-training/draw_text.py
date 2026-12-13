"""Draws lines of text with a known content, as printed on parts: codes of
letters and digits, bright on dark or dark on bright, slightly turned, blurred
and noisy. The fonts are those of this computer and stay on it; only pictures
are made, into the cache.

    python draw_text.py <folder> <count> <seed>
"""

import json
import math
import random
import sys
from pathlib import Path

import numpy
from PIL import Image, ImageDraw, ImageFilter, ImageFont

folder, count, seed = Path(sys.argv[1]), int(sys.argv[2]), int(sys.argv[3])
dice, noise = random.Random(seed), numpy.random.default_rng(seed)
places = [Path("C:/Windows/Fonts"), Path("/usr/share/fonts"), Path("/Library/Fonts"), Path("/System/Library/Fonts/Supplemental")]
wanted = ["arial.ttf", "arialbd.ttf", "consola.ttf", "consolab.ttf", "segoeui.ttf", "segoeuib.ttf", "tahoma.ttf", "verdana.ttf",
          "verdanab.ttf", "calibri.ttf", "calibrib.ttf", "DejaVuSans.ttf", "DejaVuSansMono.ttf", "LiberationSans-Regular.ttf", "Arial.ttf"]
fonts = [f for p in places if p.is_dir() for f in p.rglob("*.ttf") if f.name in wanted]

LETTERS, DIGITS = "ABCDEFGHJKLMNOPQRSTUVWXYZ", "0123456789"


def code():
    """O and 0 in every place: a code says nothing about which it is, so the
    picture has to."""
    def some(characters, least, most):
        return "".join(dice.choice(characters) for _ in range(dice.randint(least, most)))

    groups = [some(LETTERS + "O" * 4, 1, 4), some(DIGITS + "0" * 3, 1, 5), some(LETTERS + DIGITS + "O0" * 4, 2, 6)]
    dice.shuffle(groups)
    return dice.choice(["-", "-", " ", "/", ""]).join(groups[: dice.randint(1, 3)])


folder.mkdir(parents=True, exist_ok=True)
truth = []
for i in range(count):
    text = code()
    size = dice.randint(26, 48)
    font = ImageFont.truetype(str(dice.choice(fonts)), size) if fonts else ImageFont.load_default(size)
    left, top, right, bottom = font.getbbox(text)
    border = dice.randint(5, 14)
    width, height = right - left + 2 * border, bottom - top + 2 * border
    bright, dark = dice.randint(170, 255), dice.randint(10, 100)
    ink, ground = ([bright] * 3, [dark // 3, dark, min(255, dark + dice.randint(0, 90))]) if dice.random() < 0.7 else ([dark] * 3, [bright] * 3)
    picture = Image.new("RGB", (width, height), tuple(ground))
    ImageDraw.Draw(picture).text((border - left, border - top), text, font=font, fill=tuple(ink))
    picture = picture.rotate(dice.uniform(-3, 3), Image.Resampling.BICUBIC, fillcolor=tuple(ground))
    squeeze = dice.uniform(0.75, 1.15)
    picture = picture.resize((max(8, math.floor(width * squeeze)), height), Image.Resampling.BICUBIC)
    picture = picture.filter(ImageFilter.GaussianBlur(dice.uniform(0, 1.6)))
    pixels = numpy.asarray(picture, dtype=float) + noise.normal(0, dice.uniform(1, 12), (picture.height, picture.width, 3))
    Image.fromarray(pixels.clip(0, 255).astype("uint8")).save(folder / f"{folder.name}-{i:05}.png")
    truth.append({"file": f"{folder.name}-{i:05}.png", "text": text})
(folder / "truth.json").write_text(json.dumps(truth), encoding="utf-8")
print(len(truth), "lines,", len(fonts), "fonts")
