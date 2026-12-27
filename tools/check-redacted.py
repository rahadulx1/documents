"""Looks for text left under the marks of redacted files, with poppler's pdftotext: a reader that
shares nothing with Documents. The folder is the one `DOCUMENTS_KEEP` names for the `real_redact` test.

    python3 -I tools/check-redacted.py <folder>
"""

import pathlib
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor


def text(pdf, page, box):
    x0, y0, x1, y1 = box
    # A little more than the mark: poppler takes a letter only when all of it is inside.
    h = (y1 - y0) * -0.25
    args = ["pdftotext", "-q", "-r", "720", "-cropbox", "-f", page, "-l", page]
    args += ["-x", str(max(0, round(x0 * 10 - 5))), "-y", str(max(0, round((y0 + h) * 10)))]
    args += ["-W", str(max(1, round((x1 - x0) * 10 + 10))), "-H", str(max(1, round((y1 - y0 - 2 * h) * 10)))]
    try:
        r = subprocess.run([*args, str(pdf), "-"], capture_output=True, timeout=20)
    except subprocess.TimeoutExpired:
        return ""
    return "".join(r.stdout.decode("utf-8", "replace").split())


def look(note):
    path, page, boxes, word = note.read_text().split("\n")[:4]
    pdf = note.with_suffix(".pdf")
    boxes = [[float(v) for v in b.split()] for b in boxes.split(",")[:6]]
    before = "".join(text(path, page, b) for b in boxes)
    after = "".join(text(pdf, page, b) for b in boxes)
    return pdf.name, word, before, after


notes = sorted(pathlib.Path(sys.argv[1]).glob("*.txt"))
with ThreadPoolExecutor(6) as pool:
    seen = list(pool.map(look, notes))
found = [s for s in seen if s[2]]
# A neighbour's letters are read too: only a piece of the word itself counts.
left = [s for s in seen if any(s[1][i : i + 2] in s[3] for i in range(len(s[1]) - 1))]
print(f"{len(seen)} redactions; pdftotext reads something under {len(found)} marks before, a piece of the word under {len(left)} after")
for name, word, before, after in left:
    print(f"  {name} {word!r}: before {before[:60]!r}, after {after[:60]!r}")
