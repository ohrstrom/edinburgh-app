# /// script
# dependencies = ["fonttools"]
# ///
"""Digits of equal width from Figtree, as a font of their own: egui has no OpenType features (`tnum`).

uv run devsupport/fonts/tabular.py
"""

from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

fonts = Path(__file__).parents[2] / "assets/fonts"
font = TTFont(fonts / "Figtree-Variable.ttf", recalcTimestamp=False)

gsub = font["GSUB"].table
tabular = {}
for record in gsub.FeatureList.FeatureRecord:
    if record.FeatureTag == "tnum":
        for index in record.Feature.LookupListIndex:
            for table in gsub.LookupList.Lookup[index].SubTable:
                tabular |= getattr(table, "ExtSubTable", table).mapping

digits = {code: tabular[name] for code, name in font.getBestCmap().items() if chr(code) in "0123456789"}
assert len(digits) == 10
for table in font["cmap"].tables:
    if table.isUnicode():
        table.cmap = {**table.cmap, **digits}

options = subset.Options(layout_features=[], notdef_outline=True)
subsetter = subset.Subsetter(options)
subsetter.populate(unicodes=digits)
subsetter.subset(font)
assert len({font["hmtx"][name][0] for name in font.getBestCmap().values()}) == 1
font.save(fonts / "Figtree-Tabular.ttf")
