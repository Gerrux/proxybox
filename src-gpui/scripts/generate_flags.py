"""Rasterize the local Twemoji flag font into the embedded PNG collection.

Run with Python, fonttools, and Pillow. GSUB identifies country ligatures.
COLR and CPAL provide the artwork contours and colors. Each contour is
rasterized by FreeType so neither HarfBuzz nor a color-font renderer is needed.
"""

from io import BytesIO
from pathlib import Path
from struct import pack

from fontTools.ttLib import TTFont
from PIL import Image, ImageChops, ImageDraw, ImageFont

BASE = Path(__file__).resolve().parents[1]
COUNTRY_SLOTS = 26 * 26
SIZE = 64
RASTER_SIZE = 128
LAYER_START = 0xE000


def country_glyphs(font):
    cmap = font.getBestCmap()
    indicators = {cmap[0x1F1E6 + letter]: letter for letter in range(26)}
    for lookup in font["GSUB"].table.LookupList.Lookup:
        for table in lookup.SubTable:
            for initial, ligatures in getattr(table, "ligatures", {}).items():
                if initial not in indicators:
                    continue
                for ligature in ligatures:
                    if len(ligature.Component) != 1:
                        continue
                    final = ligature.Component[0]
                    if final in indicators:
                        slot = indicators[initial] * 26 + indicators[final]
                        yield slot, ligature.LigGlyph


def rasterize(font):
    regions = dict(country_glyphs(font))
    color_layers = font["COLR"].ColorLayers
    palette = font["CPAL"].palettes[0]
    layer_names = sorted({layer.name for glyph in regions.values() for layer in color_layers[glyph]})
    layer_chars = {name: LAYER_START + index for index, name in enumerate(layer_names)}

    # FreeType can rasterize each outline by codepoint even when Pillow's
    # shaping backend cannot select regional-indicator ligatures.
    for cmap in font["cmap"].tables:
        if cmap.isUnicode():
            cmap.cmap.update({codepoint: name for name, codepoint in layer_chars.items()})
    font_bytes = BytesIO()
    font.save(font_bytes)
    font_bytes.seek(0)
    outlines = ImageFont.truetype(font_bytes, RASTER_SIZE)
    canvas = (RASTER_SIZE * 2, RASTER_SIZE * 2)
    origin = (RASTER_SIZE // 2, RASTER_SIZE // 2)
    masks = {}
    for name, codepoint in layer_chars.items():
        mask = Image.new("L", canvas)
        ImageDraw.Draw(mask).text(origin, chr(codepoint), fill=255, font=outlines)
        masks[name] = mask

    for slot, glyph in regions.items():
        picture = Image.new("RGBA", canvas)
        for layer in color_layers[glyph]:
            color = palette[layer.colorID]
            rgba = Image.new("RGBA", canvas, (color.red, color.green, color.blue))
            alpha = masks[layer.name]
            if color.alpha != 255:
                alpha = ImageChops.multiply(alpha, Image.new("L", canvas, color.alpha))
            rgba.putalpha(alpha)
            picture.alpha_composite(rgba)

        box = picture.getbbox()
        if box is None:
            raise ValueError(f"{glyph} has no visible color layers")
        tile = Image.new("RGBA", (SIZE, SIZE))
        artwork = picture.crop(box)
        artwork.thumbnail(tile.size, Image.Resampling.LANCZOS)
        tile.alpha_composite(artwork, ((SIZE - artwork.width) // 2, (SIZE - artwork.height) // 2))
        output = BytesIO()
        tile.save(output, "PNG", optimize=True)
        yield slot, output.getvalue()


def main():
    font = TTFont(BASE / "fonts" / "Flags.ttf")
    images = dict(rasterize(font))
    if not images:
        raise ValueError("The font contains no country flags")

    # An offset per uppercase two-letter code, plus the end offset. A
    # missing code has equal start and end offsets. PNGs follow this table.
    data = bytearray()
    offsets = []
    for slot in range(COUNTRY_SLOTS):
        offsets.append(len(data))
        data.extend(images.get(slot, b""))
    offsets.append(len(data))
    path = BASE / "fonts" / "flags-png.bin"
    path.write_bytes(pack(f"<{len(offsets)}I", *offsets) + data)
    print(f"Wrote {len(images)} color flags at {SIZE}x{SIZE} pixels to {path}")


if __name__ == "__main__":
    main()
