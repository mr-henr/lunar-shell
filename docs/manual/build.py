"""Builds the Lunar Shell user manual PDF from the HTML sources in `source/`.

The manual is plain HTML and CSS printed by headless Chrome. The build runs
twice: the first pass finds the page of every heading (through the table of
contents links), the second writes those numbers into the table of contents.
Finally the PDF gets bookmarks and metadata.

Requirements: Google Chrome or Chromium, Python 3.10+ and PyMuPDF
(`pip install pymupdf`).

Usage:
    python docs/manual/build.py [--chrome PATH]
"""

from __future__ import annotations

import argparse
import html as htmlmod
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import pymupdf

HERE = Path(__file__).resolve().parent
SOURCE = HERE / "source"
OUTPUT = HERE / "Lunar-Shell-Manual-do-Usuario.pdf"
TITLE = "Lunar Shell — Manual do Usuário"


def find_chrome(explicit: str | None) -> str:
    candidates = [explicit] if explicit else []
    candidates += ["google-chrome", "chromium", "chromium-browser", "chrome", "msedge"]
    for c in candidates:
        if c and (shutil.which(c) or Path(c).exists()):
            return shutil.which(c) or c
    for p in (
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    ):
        if Path(p).exists():
            return p
    sys.exit("Chrome, Chromium or Edge not found; pass --chrome PATH")


def assemble(pages: dict[str, int]) -> tuple[str, list[tuple[int, str, str]]]:
    """Joins the parts, numbers the headings and builds the table of contents."""
    body = "".join(p.read_text(encoding="utf-8") for p in sorted((SOURCE / "parts").glob("*.html")))
    toc: list[tuple[str, str, str, str]] = []
    counter = 0
    out = ""
    for part in re.split(r'(?=<section class="chapter")', body):
        m = re.search(r'data-n="([^"]+)"', part)
        number = m.group(1) if m else ""

        def h1(match: re.Match) -> str:
            nonlocal counter
            counter += 1
            toc.append(("ch", f"c{counter}", number, re.sub("<[^>]+>", "", match.group(1))))
            return f'<h1 id="c{counter}">{match.group(1)}</h1>'

        def h2(match: re.Match) -> str:
            nonlocal counter
            counter += 1
            toc.append(("sec", f"s{counter}", "", re.sub("<[^>]+>", "", match.group(1))))
            return f'<h2 id="s{counter}">{match.group(1)}</h2>'

        part = re.sub(r"<h1>(.*?)</h1>", h1, part)
        part = re.sub(r"<h2>(.*?)</h2>", h2, part)
        out += part

    items = ""
    for kind, ident, number, title in toc:
        page = pages.get(ident, "00")
        num = f'<span class="n">{number}</span>' if kind == "ch" else ""
        items += (
            f'<li class="{kind}"><a href="#{ident}">{num}{title}'
            f'<span class="dots"></span><span class="pg">{page}</span></a></li>'
        )
    contents = f'<section class="toc"><h2 style="margin-top:0">Sumário</h2><ol>{items}</ol></section>'
    cover = (SOURCE / "cover.html").read_text(encoding="utf-8")
    doc = (
        f'<!DOCTYPE html><html lang="pt-BR"><head><meta charset="utf-8"><title>{TITLE}</title>'
        f'<link rel="stylesheet" href="style.css"></head><body>{cover}{contents}{out}</body></html>'
    )
    outline = []
    for kind, ident, number, title in toc:
        label = htmlmod.unescape(title)
        if kind == "ch":
            label = f"Apêndice: {label}" if number == "A" else f"{number}. {label}"
        outline.append((1 if kind == "ch" else 2, label, ident))
    return doc, outline


def render(chrome: str, doc: str, pdf: Path) -> None:
    page = SOURCE / "manual.html"
    page.write_text(doc, encoding="utf-8")
    try:
        subprocess.run(
            [chrome, "--headless=new", "--disable-gpu", "--no-sandbox", "--no-pdf-header-footer",
             f"--print-to-pdf={pdf}", page.as_uri()],
            check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
    finally:
        page.unlink(missing_ok=True)


def heading_pages(pdf: Path, outline: list[tuple[int, str, str]]) -> dict[str, int]:
    """Reads the target page of each table of contents link, in reading order."""
    doc = pymupdf.open(pdf)
    links = []
    for index in range(1, min(4, doc.page_count)):
        width = doc[index].rect.width
        for link in doc[index].get_links():
            if "page" in link and link.get("kind") in (pymupdf.LINK_GOTO, pymupdf.LINK_NAMED):
                links.append((index, link["from"].x0 > width / 2, link["from"].y0, link["page"] + 1))
    links.sort()
    return {ident: page for (_, _, ident), (*_, page) in zip(outline, links)}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--chrome", help="path to Chrome, Chromium or Edge")
    args = parser.parse_args()
    chrome = find_chrome(args.chrome)

    with tempfile.TemporaryDirectory() as tmp:
        draft = Path(tmp) / "draft.pdf"
        doc, outline = assemble({})
        render(chrome, doc, draft)
        pages = heading_pages(draft, outline)
        doc, outline = assemble(pages)
        render(chrome, doc, draft)

        pdf = pymupdf.open(draft)
        bookmarks = [[1, "Capa", 1], [1, "Sumário", 2]]
        bookmarks += [[level, label, pages[ident]] for level, label, ident in outline]
        pdf.set_toc(bookmarks)
        pdf.set_metadata({
            "title": TITLE,
            "author": "Lunar Shell",
            "subject": "Guia de instalação, uso e personalização do Lunar Shell",
            "keywords": "Lunar Shell, Windows, manual",
            "creator": "Lunar Shell",
            "producer": "Lunar Shell",
        })
        pdf.save(OUTPUT, garbage=3, deflate=True)
        count = pdf.page_count
        pdf.close()
    print(f"{OUTPUT.name}: {count} pages")


if __name__ == "__main__":
    main()
