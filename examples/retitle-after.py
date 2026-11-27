#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""An example `after` hook for `researcher --retitle`.

Set it in config.toml:

    [retitle]
    after = "python3 /path/to/retitle-after.py"

`researcher --retitle` runs it after a run that changed something and sets RESEARCHER_RETITLED
to a JSON file: a list of changes, each one of

    {"kind": "rename",  "from": "Research/old", "to": "Research/New 2026", "files": [[old path, new path], ...]}
    {"kind": "import",  "from": "<source>", "to": ["<new file>", ...], "id": "Research/New 2026"}
    {"kind": "archive", "from": "<source>", "to": "<archive path>", "id": "..."}

This script does two optional jobs; each is switched on by an environment variable (put them in
the config's `after` line, `after = "env X=y python3 ..."`, or in a wrapper script):

  RETITLE_MIRROR   A second copy of the library (a backup drive, a synced folder), laid out like
                   RETITLE_LIBRARY. Renames are done there too, so the copy does not keep the old
                   name next to the new one (a backup tool that only copies would). When the
                   copy already has the new name, the old file is moved to RETITLE_ASIDE if that
                   is set, else left. When the mirror is not there (a drive that is not plugged
                   in) the renames wait in RETITLE_QUEUE and are done at the next run that has
                   something to do.
  RETITLE_LIBRARY  The library folder (your `library` setting). Needed with RETITLE_MIRROR.
  RETITLE_ASIDE    A folder for old mirror files that would be overwritten. Never deleted.
  RETITLE_QUEUE    Where waiting renames are kept (default ~/.local/state/retitle-queue.json).

  RETITLE_LIST     An HTML list of your documents with `<ol>` blocks under `<h2>` headings.
                   Each imported paper becomes a line under "New arrivals" (made at the top
                   when missing, with a count), so you can sort it into a topic by hand. The
                   old file is kept as FILE.bak-retitle first.
  RETITLE_LIST_CMD A command that renders the list, with {html} replaced by the file, for
                   example `my-pdf-maker {html} {pdf}`; {pdf} is the file next to it with
                   .pdf. Leave out to only edit the HTML.

Nothing is ever deleted. Plain Python 3, no packages.
"""
import datetime
import html
import json
import os
import re
import shlex
import shutil
import subprocess
import sys

ARRIVALS = "New arrivals"


def env_path(name):
    v = os.environ.get(name)
    return os.path.expanduser(v) if v else None


LIBRARY = env_path("RETITLE_LIBRARY")
MIRROR = env_path("RETITLE_MIRROR")
ASIDE = env_path("RETITLE_ASIDE")
QUEUE = env_path("RETITLE_QUEUE") or os.path.expanduser("~/.local/state/retitle-queue.json")
LIST = env_path("RETITLE_LIST")
LIST_CMD = os.environ.get("RETITLE_LIST_CMD")


def stamp():
    return datetime.datetime.now().strftime("%Y%m%d-%H%M%S")


def mirror_renames(pairs):
    """pairs: [[old, new], ...] inside LIBRARY. Returns the ones that must wait."""
    waiting = []
    lib = os.path.realpath(LIBRARY)
    for old, new in pairs:
        old, new = os.path.realpath(old), os.path.realpath(new)
        if not (old.startswith(lib + os.sep) and new.startswith(lib + os.sep)):
            continue  # not in the library: nothing to mirror
        if not os.path.isdir(MIRROR):
            waiting.append([old, new])
            continue
        rel_old, rel_new = os.path.relpath(old, lib), os.path.relpath(new, lib)
        m_old, m_new = os.path.join(MIRROR, rel_old), os.path.join(MIRROR, rel_new)
        if not os.path.lexists(m_old):
            continue  # never copied there: the next backup brings the new name
        if os.path.lexists(m_new):
            if ASIDE:
                os.makedirs(ASIDE, exist_ok=True)
                shutil.move(m_old, os.path.join(ASIDE, os.path.basename(m_old) + ".bak-retitle-" + stamp()))
                print(f"retitle-after: old mirror copy set aside: {m_old}")
            continue
        os.makedirs(os.path.dirname(m_new), exist_ok=True)
        os.rename(m_old, m_new)
        print(f"retitle-after: mirror renamed {rel_old} -> {rel_new}")
    return waiting


def add_arrivals(names):
    if not names or not os.path.isfile(LIST):
        return
    raw = open(LIST, encoding="utf-8").read()
    have = {html.unescape(m) for m in re.findall(r"<li>(.*?)(?: <span|</li>)", raw)}
    new = [n for n in names if n not in have]
    if not new:
        return
    shutil.copy2(LIST, LIST + ".bak-retitle")
    today = datetime.date.today()
    lines = "".join(
        f'<li>{html.escape(n)} <span class="d">· research · {today.day} {today.strftime("%b")} · new, sort me</span></li>\n'
        for n in new
    )
    m = re.search(r"<h2>" + ARRIVALS + r" \((\d+)\)</h2>\n<ol>\n", raw)
    if m:
        count = int(m.group(1)) + len(new)
        raw = raw[: m.start()] + f"<h2>{ARRIVALS} ({count})</h2>\n<ol>\n" + lines + raw[m.end():]
    else:
        block = f"<h2>{ARRIVALS} ({len(new)})</h2>\n<ol>\n{lines}</ol>\n\n"
        i = raw.find("<h2>")
        i = i if i >= 0 else raw.rfind("</body>")
        raw = raw[:i] + block + raw[i:]
    tmp = LIST + ".tmp"
    open(tmp, "w", encoding="utf-8").write(raw)
    os.replace(tmp, LIST)
    print(f"retitle-after: list +{len(new)}: {', '.join(new)}")
    if LIST_CMD:
        pdf = os.path.splitext(LIST)[0] + ".pdf"
        cmd = LIST_CMD.replace("{html}", shlex.quote(LIST)).replace("{pdf}", shlex.quote(pdf))
        r = subprocess.run(cmd, shell=True, capture_output=True, text=True)
        if r.returncode != 0:
            print(f"retitle-after: render failed: {r.stderr.strip()[:300]}", file=sys.stderr)
            sys.exit(1)


def main():
    path = os.environ.get("RESEARCHER_RETITLED")
    changes = json.load(open(path, encoding="utf-8")) if path and os.path.isfile(path) else []
    if MIRROR and LIBRARY:
        pairs = json.load(open(QUEUE, encoding="utf-8")) if os.path.isfile(QUEUE) else []
        for c in changes:
            if c.get("kind") == "rename":
                pairs.extend(c.get("files", []))
        waiting = mirror_renames(pairs)
        if waiting:
            os.makedirs(os.path.dirname(QUEUE), exist_ok=True)
            json.dump(waiting, open(QUEUE, "w", encoding="utf-8"))
        elif os.path.isfile(QUEUE):
            os.remove(QUEUE)
    if LIST:
        add_arrivals([c["id"].rsplit("/", 1)[-1] for c in changes if c.get("kind") == "import"])


if __name__ == "__main__":
    main()
