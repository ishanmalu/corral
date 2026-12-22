#!/usr/bin/env python3
"""Writes THIRD_PARTY_NOTICES.txt: the licences of every Rust crate and npm package in the Mac app.

Run it after changing dependencies, once `bun install` and a cargo build have fetched them:
    python3 scripts/notices.py
"""
import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "THIRD_PARTY_NOTICES.txt"
# Named by React's package.json, but only used by its build.
NOT_SHIPPED = {"loose-envify", "js-tokens"}
LICENCE = re.compile(r"^(licen[cs]e|copying|copyright|notice|unlicense)", re.I)

MIT = """MIT License

{who}

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""

BSD3 = """BSD 3-Clause License

{who}

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its
   contributors may be used to endorse or promote products derived from
   this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE."""


def crates():
    """Crates linked into the app, on both kinds of Mac: (name, version, licence, authors, folder)."""
    cmd = ["cargo", "metadata", "--locked", "--format-version", "1"]
    for t in ("aarch64-apple-darwin", "x86_64-apple-darwin"):
        cmd += ["--filter-platform", t]
    meta = json.loads(subprocess.run(cmd, cwd=ROOT, check=True, capture_output=True, text=True).stdout)
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    ours, seen, todo = set(meta["workspace_members"]), set(), list(meta["workspace_members"])
    while todo:
        i = todo.pop()
        if i in seen:
            continue
        seen.add(i)
        # kind None is a normal dependency; build and test ones aren't in the app.
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    for i in seen - ours:
        p = packages[i]
        yield p["name"], p["version"], p["license"] or "see text", p["authors"], Path(p["manifest_path"]).parent


def npm():
    """The packages in package.json's dependencies, and what they need."""
    todo = [(n, ROOT) for n in json.loads((ROOT / "package.json").read_text())["dependencies"]]
    seen = set()
    while todo:
        name, at = todo.pop()
        # Node's rule: the nearest node_modules, going up.
        folder = next(d / "node_modules" / name for d in (at, *at.parents) if (d / "node_modules" / name).is_dir())
        if name in NOT_SHIPPED or folder in seen:
            continue
        seen.add(folder)
        p = json.loads((folder / "package.json").read_text())
        todo += [(n, folder) for n in p.get("dependencies", {})]
        yield p["name"], p["version"], p.get("license", "see text"), [], folder


def texts(folder):
    files = sorted(f for f in folder.iterdir() if f.is_file() and LICENCE.match(f.name) and f.suffix != ".spdx")
    return [f.read_text(errors="replace").replace("\r\n", "\n").strip("\n") for f in files]


def standard(name, licence, authors, folder, known):
    """The usual text for a package that ships without one."""
    who = ", ".join(re.sub(r"\s*<.*?>", "", a) for a in authors) or f"the {name} authors"
    spdx = folder / "LICENSE.spdx"
    if spdx.is_file() and (m := re.search(r"PackageCopyrightText: (.+)", spdx.read_text())):
        who = m[1].strip()
    who = f"Copyright (c) {who}"
    if re.search(r"\bMIT\b", licence):
        return MIT.format(who=who)
    if "BSD-3-Clause" in licence:
        return BSD3.format(who=who)
    for key, title in (("MPL-2.0", "Mozilla Public License Version 2.0"), ("Apache-2.0", "Apache License")):
        if key in licence:
            return next(t for t in known if title in t[:200])
    raise SystemExit(f"{name}: no licence file, and no standard text here for {licence}")


def main():
    packages = [("crates.io", *c) for c in sorted(crates())] + [("npm", *n) for n in sorted(npm())]
    found = {p[:3]: texts(p[5]) for p in packages}
    known = [t for ts in found.values() for t in ts]
    groups = {}  # the same text once, whatever its line breaks
    for where, name, version, licence, authors, folder in packages:
        for t in found[where, name, version] or [standard(name, licence, authors, folder, known)]:
            groups.setdefault(" ".join(t.split()), (t, []))[1].append(f"{name} {version}")

    out = [
        "Corral includes the open source software below. Thank you to everyone who made it.",
        "Made by scripts/notices.py; don't edit by hand.",
        "",
        "Corral is built with Rust, so it also contains Rust's standard library",
        "(MIT OR Apache-2.0, Copyright (c) The Rust Project Developers).",
        "",
        "Packages under MPL-2.0 are used unmodified. Their source is at",
    ]
    out += [f"  https://crates.io/crates/{p[1]}/{p[2]}" for p in packages if "MPL-2.0" in p[3]]
    out += ["", "PACKAGES", ""]
    out += [f"{name} {version} ({where}): {licence}" for where, name, version, licence, *_ in packages]
    out += ["", "LICENCE TEXTS"]
    for t, names in groups.values():
        out += ["", "=" * 80, "Used by: " + ", ".join(dict.fromkeys(names)), "=" * 80, "", t]
    text = "\n".join(out) + "\n"
    assert str(Path.home()) not in text, "a path from this Mac got in"
    OUT.write_text(text)
    print(f"{OUT.name}: {len(packages)} packages, {len(groups)} texts, {len(text) // 1024} KB")


if __name__ == "__main__":
    main()
