#!/usr/bin/env python3
"""Find the real sidebar/content boundary in isolated Chatarium QA screenshots.

This deliberately relies on two stable panel background fills, not text/OCR
or hard-coded window coordinates. Fail closed when the UI cannot be located.
"""
from pathlib import Path
import sys
from PIL import Image

# Must match apps/desktop/src/ui/theme.rs. The contrasting stroke is on
# the boundary, not sampled in the interior.
SIDEBAR = (23, 25, 30)
# Native center panel fill; boundary stroke is deliberately excluded.
CONTENT = (15, 17, 20)


def sidebar_edge(image):
    if image.width < 850 or image.height < 600:
        raise AssertionError(f"unsupported native QA screenshot size: {image.size}")
    # Check below either compact or expanded conversation headers. The live
    # connectivity row intentionally makes the header taller; a single y=110
    # probe would incorrectly sample that header instead of the reader.
    # The grey grab handle may sit immediately after the sidebar. Look beyond
    # it for the main-panel fill and require a solid sidebar run.
    for y in (140, 160, 190, 110):
        for x in range(260, min(650, image.width - 260)):
            if (
                all(image.getpixel((x - offset, y)) == SIDEBAR for offset in range(1, 7))
                and image.getpixel((x, y)) != SIDEBAR
                and image.getpixel((x + 40, y)) == CONTENT
            ):
                return x
    raise AssertionError("cannot locate Chatarium sidebar boundary; layout changed")


def self_test():
    from PIL import Image, ImageDraw

    image = Image.new("RGB", (1440, 960), CONTENT)
    draw = ImageDraw.Draw(image)
    draw.rectangle((0, 0, 289, 959), fill=SIDEBAR)
    draw.line((290, 0, 290, 959), fill=(52, 56, 64), width=1)
    assert sidebar_edge(image) == 290
    print("CHATARIUM_QA_PANEL_GEOMETRY_SELF_TEST PASS")


def main(argv):
    if argv == ["--self-test"]:
        self_test()
        return
    if len(argv) != 1:
        raise SystemExit("usage: panel_geometry.py SCREENSHOT.png | --self-test")
    with Image.open(Path(argv[0])) as screenshot:
        x = sidebar_edge(screenshot.convert("RGB"))
    print(x)


if __name__ == "__main__":
    main(sys.argv[1:])
