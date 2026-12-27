#!/usr/bin/env python3
"""Checks docs/app-review-notes.txt, the text pasted into App Store Connect →
App Review Information → Notes.

App Review held Takt 1.0 on 17 November 2026 under guideline 2.1 (Information
Needed) and asked for six things in the Notes. This makes sure the notes still
answer all six, in order. It also checks that they fit Apple's 4000 characters,
carry no password, and that every on-screen label they quote ("Sync",
"Delete account…") is still a string in the iPhone app. A renamed button would
otherwise send the reviewer looking for something that isn't there.

    python3 -I scripts/check_app_review_notes.py
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
NOTES = ROOT / "docs" / "app-review-notes.txt"
IOS = ROOT / "mobile" / "ios"
LIMIT = 4000

# Apple's six requests, in its order; each needs a numbered heading.
SECTIONS = [
    "SCREEN RECORDING",
    "PURPOSE AND AUDIENCE",
    "HOW TO USE IT",
    "EXTERNAL SERVICES",
    "REGIONS",
    "REGULATION",
]


def quoted_labels(text):
    """The "labels" quoted in the notes. Anything with a space-free URL is
    skipped, and so is a lone symbol like "+"."""
    return [q for q in re.findall(r'"([^"\n]+)"', text) if "://" not in q and re.search(r"[A-Za-z]", q)]


def label_in_source(label, sources):
    # The label opens a Swift string literal: "Sync", or "Subscribe — \(…)".
    pattern = re.compile(r'"' + re.escape(label) + r'(?:"|\s|\\\()')
    return any(pattern.search(s) for s in sources)


def problems(text, sources):
    found = []
    if len(text) > LIMIT:
        found.append(f"the notes are {len(text)} characters; App Store Connect takes {LIMIT}")
    headings = re.findall(r"^(\d+)\. ([A-Z][A-Z ]+)$", text, re.M)
    expected = [(str(i), name) for i, name in enumerate(SECTIONS, 1)]
    if headings != expected:
        found.append(f"the headings should be {expected}, not {headings}")
    if re.search(r"(?i)password\s*[:=]\s*\S", text):
        found.append("the notes look like they contain a password; it goes in the Sign-In Information fields")
    for label in quoted_labels(text):
        if not label_in_source(label, sources):
            found.append(f'"{label}" is quoted as an on-screen label but is not a string in {IOS.relative_to(ROOT)}')
    return found


def main():
    text = NOTES.read_text(encoding="utf-8")
    sources = [p.read_text(encoding="utf-8") for p in IOS.rglob("*.swift")]
    found = problems(text, sources)
    for p in found:
        print(f"{NOTES.relative_to(ROOT)}: {p}", file=sys.stderr)
    if not found:
        print(f"{NOTES.relative_to(ROOT)}: ok ({len(text)} characters, {len(quoted_labels(text))} labels checked)")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
