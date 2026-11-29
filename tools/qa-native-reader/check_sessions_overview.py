#!/usr/bin/env python3
"""Check that Overview replaces the chat reader and Chats restores it.

Uses only disposable native GUI screenshots. No OCR, account state or network.
"""
from pathlib import Path
import sys
from PIL import Image, ImageChops


def changed_pixels(left, right, box, threshold=20):
    diff = ImageChops.difference(left.crop(box), right.crop(box)).convert("L")
    histogram = diff.histogram()
    return sum(histogram[threshold + 1 :])


def check(initial, overview, returned):
    if initial.size != overview.size or initial.size != returned.size:
        raise AssertionError(
            f"workspace navigation screenshots differ in size: "
            f"{initial.size}, {overview.size}, {returned.size}"
        )
    width, height = initial.size
    if width < 860 or height < 560:
        raise AssertionError(f"unexpected production screenshot size: {initial.size}")
    central = (300, 0, width, height)
    reader = (300, 150, width, min(575, height - 1))
    overview_delta = changed_pixels(initial, overview, central)
    returned_delta = changed_pixels(initial, returned, reader)
    if overview_delta < 30_000:
        raise AssertionError(
            f"Overview did not replace the central workspace: {overview_delta} changed pixels"
        )
    if returned_delta > 12_000:
        raise AssertionError(
            f"Chats did not restore the reader surface: {returned_delta} changed pixels"
        )
    return overview_delta, returned_delta


def self_test():
    initial = Image.new("RGB", (1180, 760), (15, 17, 20))
    returned = initial.copy()
    overview = initial.copy()
    from PIL import ImageDraw

    draw = ImageDraw.Draw(overview)
    draw.rectangle((330, 40, 700, 100), fill=(72, 78, 88))
    draw.rectangle((330, 130, 540, 220), fill=(92, 100, 112))
    draw.rectangle((560, 130, 770, 220), fill=(92, 100, 112))
    draw.rectangle((330, 240, 950, 340), fill=(72, 78, 88))
    deltas = check(initial, overview, returned)
    assert deltas[0] >= 30_000 and deltas[1] == 0, deltas
    try:
        check(initial, initial, returned)
    except AssertionError:
        pass
    else:
        raise AssertionError("identical chat screen was accepted as Overview")
    print("CHATARIUM_QA_SESSIONS_OVERVIEW_SELF_TEST PASS")


def main(argv):
    if argv == ["--self-test"]:
        self_test()
        return
    if len(argv) != 3:
        raise SystemExit(
            "usage: check_sessions_overview.py --self-test | INITIAL.png OVERVIEW.png CHATS.png"
        )
    images = []
    for path in argv:
        with Image.open(Path(path)) as source:
            image = source.convert("RGB")
        images.append(image)
    overview_delta, returned_delta = check(*images)
    print(
        "CHATARIUM_QA_SESSIONS_OVERVIEW PASS "
        f"overview_pixels={overview_delta} restored_reader_pixels={returned_delta}"
    )


if __name__ == "__main__":
    main(sys.argv[1:])
