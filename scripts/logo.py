#!/usr/bin/env python3
"""Draws the logo: the symbol, the wordmark for light and dark pages, and the picture for links to the repository.

  python3 scripts/logo.py          # write docs/assets/rattle-*.svg
  python3 scripts/logo.py --check  # or say which are not what this file gives

The symbol is an R of three parts: a square bracket for code, a chevron, and a leg that turns into a check mark. The
letters are strokes drawn here, so that the logo needs no font and looks the same everywhere.
"""

import sys
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "docs/assets"
CHARCOAL, PAPER = "#23272e", "#f0f2f5"
ORANGE, GLOW = "#d9531e", "#f0703a"  # on light, and on dark

# In a square of 136.
BODY = "M41 112H24.5V21H61L81.5 41.5L61 62H43"
CHECK = "M51 75.5L82 106.5L110 78.5"

# Each letter: how far the next one is, and its strokes. The baseline is 0, small letters reach 46, capitals 70.
LETTERS = {
    "R": (49, "M5 0V-65H24A17.5 17.5 0 0 1 24 -30H5M22 -32L49 9"),
    "A": (54, "M2 8L25.5 -66H28.5L52 8M12 -20H42"),
    "a": (49, "M41 0V-46M41 -23A18 18 0 1 1 5 -23A18 18 0 1 1 41 -23"),
    "t": (30, "M11 -61V-15Q11 -5 21 -5H27M0 -41H27"),
    "l": (16, "M5 0V-70"),
    "e": (47, "M5 -23H41A18 18 0 1 0 36 -10.5"),
    "n": (46, "M5 0V-46M5 -25A16 16 0 0 1 37 -25V0"),
    "y": (44, "M1 -54L22 -4M43 -54L17 8Q13 17 3 16"),
    "h": (46, "M5 0V-70M5 -25A16 16 0 0 1 37 -25V0"),
    "i": (16, "M5 0V-46M5 -54V-65"),
    "g": (49, "M41 -46V1Q41 17 24 17Q14 17 8 11M41 -23A18 18 0 1 1 5 -23A18 18 0 1 1 41 -23"),
}


def symbol(body, check):
    return (f'<g fill="none" stroke-width="15" stroke-miterlimit="10"><path stroke="{body}" d="{BODY}"/>'
            f'<path stroke="{check}" d="{CHECK}"/></g>')


def word(text):
    """The strokes of a text, and its width."""
    x, parts = 0, []
    for letter in text:
        if letter == " ":
            x += 22
            continue
        step, strokes = LETTERS[letter]
        # Slanted strokes end in a flat line.
        cut = {"R": ' clip-path="url(#tall)"', "A": ' clip-path="url(#tall)"', "y": ' clip-path="url(#low)"'}.get(letter, "")
        parts.append(f'<path transform="translate({x} 0)"{cut} d="{strokes}"/>')
        x += step + 6
    clips = ('<clipPath id="tall"><path d="M-9 -70H70V0H-9z"/></clipPath>'
             '<clipPath id="low"><path d="M-9 -46H70V30H-9z"/></clipPath>')
    return clips + "".join(parts), x - 6


def svg(width, height, title, body):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}" '
            f'role="img" aria-labelledby="t">\n<title id="t">{title}</title>\n{body}\n</svg>\n')


def wordmark(ink, check):
    letters, width = word("Rattle Anything")
    return svg(148 + width + 12, 136, "Rattle Anything",
               symbol(ink, check) + f'\n<g transform="translate(148 91)" fill="none" stroke="{ink}" stroke-width="10">{letters}</g>')


def preview():
    letters, width = word("Rattle Anything")
    scale = 1.4
    sans = "-apple-system, 'Segoe UI', 'Noto Sans', Helvetica, Arial, sans-serif"
    x = 96
    line = lambda y, size, fill, text: f'<text x="{x}" y="{y}" font-size="{size}" fill="{fill}" font-family="{sans}">{text}</text>'
    return svg(1280, 640, "Rattle Anything: move functions to Rattle, and know what was tested and what was proved", "\n".join([
        f'<rect width="1280" height="640" fill="{CHARCOAL}"/>',
        # The symbol again, large and quiet, cut by the edge.
        f'<g transform="translate(950 8) scale(4.6)" opacity="0.07">{symbol(PAPER, PAPER)}</g>',
        f'<g transform="translate({x - 17 * 1.35:g} 92) scale(1.35)">{symbol(PAPER, GLOW)}</g>',
        f'<g transform="translate({x} 392) scale({scale})" fill="none" stroke="{PAPER}" stroke-width="10">{letters}</g>',
        line(474, 33, PAPER, "Move Python and TypeScript functions to Rattle,"),
        line(518, 33, PAPER, "and know what was tested and what was proved."),
        f'<rect x="{x}" y="556" width="56" height="5" fill="{GLOW}"/>']))


def mark():
    return svg(136, 136, "Rattle Anything", f'<rect width="136" height="136" rx="30" fill="{CHARCOAL}"/>\n'
               f'<g transform="translate(17.5 18) scale(0.75)">{symbol(PAPER, GLOW)}</g>')


def main():
    made = {"rattle-mark.svg": mark(), "rattle-wordmark-light.svg": wordmark(CHARCOAL, ORANGE),
            "rattle-wordmark-dark.svg": wordmark(PAPER, GLOW), "rattle-social-preview.svg": preview()}
    if "--check" in sys.argv[1:]:
        wrong = [n for n, text in made.items() if not (OUT / n).is_file() or (OUT / n).read_text() != text]
        raise SystemExit(f"not what scripts/logo.py gives: {', '.join(wrong)}" if wrong else 0)
    for name, text in made.items():
        (OUT / name).write_text(text)


main()
