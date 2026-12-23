#!/usr/bin/env python3
"""The licenses of the Rust libraries inside the published servers, as Markdown.

  .github/scripts/library_licenses.py > list.md

Goes by Cargo's own data for the systems main publishes for, so it needs no upkeep when a
dependency changes. A library counts if its code ends up in the server: not what only builds it,
its tests or its macros use. It stops if there is a library whose license text it cannot give.
"""
import html.parser
import json
import os
import re
import subprocess
import sys

SYSTEMS = [
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "aarch64-apple-darwin",
    "x86_64-pc-windows-msvc",
]
TEXT = re.compile(r"\.?(licen[sc]e|copying|copyright|notice|unlicense)([-_.].*)?$", re.I)
CODE = (".rs", ".c", ".h", ".py", ".go", ".html")


def run(*command):
    return subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True).stdout


def libraries():
    """Every package that is linked into the server on one of the systems."""
    found = {}
    for system in SYSTEMS:
        data = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", system))
        packages = {p["id"]: p for p in data["packages"]}
        needs = {n["id"]: n["deps"] for n in data["resolve"]["nodes"]}
        root = data["resolve"]["root"]
        seen, todo = {root}, [root]
        while todo:
            for dep in needs[todo.pop()]:
                package = packages[dep["pkg"]]
                linked = any(kind["kind"] is None for kind in dep["dep_kinds"])
                macros = any("proc-macro" in target["kind"] for target in package["targets"])
                if linked and not macros and dep["pkg"] not in seen:
                    seen.add(dep["pkg"])
                    todo.append(dep["pkg"])
        found.update({i: packages[i] for i in seen if i != root})
    return sorted(found.values(), key=lambda p: (p["name"], p["version"]))


def texts(package):
    """The license files of a package, those of C libraries inside it too."""
    top = os.path.dirname(package["manifest_path"])
    out = []
    for folder, folders, files in os.walk(top):
        folders.sort()
        for name in sorted(files):
            if TEXT.match(name) and not name.lower().endswith(CODE):
                with open(os.path.join(folder, name), encoding="utf-8", errors="replace") as f:
                    text = f.read().replace("\r\n", "\n").strip("\n")
                if text.strip():
                    out.append(text)
    return out


class Plain(html.parser.HTMLParser):
    """The words of a web page, a line for each block."""

    def __init__(self):
        super().__init__()
        self.out, self.hidden = [], 0

    def handle_starttag(self, tag, attrs):
        self.hidden += tag in ("style", "script", "head")
        if tag in ("p", "li", "h1", "h2", "h3", "h4", "pre", "br", "summary", "div"):
            self.out.append("\n")

    def handle_endtag(self, tag):
        self.hidden -= tag in ("style", "script", "head")

    def handle_data(self, data):
        if not self.hidden:
            self.out.append(data)


def standard_library():
    """What the Rust project says about its standard library, which every server contains."""
    page = os.path.join(run("rustc", "--print", "sysroot").strip(), "share/doc/rust/COPYRIGHT-library.html")
    plain = Plain()
    with open(page, encoding="utf-8") as f:
        plain.feed(f.read())
    return re.sub(r"\n\s*\n+", "\n\n", "".join(plain.out)).strip("\n")


def fenced(text):
    fence = "```"
    while fence in text:
        fence += "`"
    return f"{fence}\n{text}\n{fence}\n"


def main():
    found = libraries()
    groups = {}  # the words of a text -> the text, and who has it
    without = []
    for package in found:
        given = texts(package)
        if not given:
            without.append(package)
        for text in given:
            users = groups.setdefault(" ".join(text.split()), (text, []))[1]
            name = f"{package['name']} {package['version']}"
            if name not in users:
                users.append(name)

    # Some packages come without their license file. Theirs is then the text another package has
    # that is under the same license and nothing else, or offers it as its LICENSE-APACHE.
    apache = next((t for w, (t, _) in groups.items() if re.match(r"Apache License Version 2\.0, January 2004", w) and "LLVM" not in w), None)
    llvm = next((t for w, (t, _) in groups.items() if re.match(r"Apache License Version 2\.0, January 2004", w) and "LLVM Exceptions to the Apache" in w), None)
    unknown = []
    for package in without:
        license = package["license"] or ""
        choices = [c.strip(" ()") for c in re.split(r" OR |/", license)] if " AND " not in license else []
        text = llvm if "Apache-2.0 WITH LLVM-exception" in choices else apache if "Apache-2.0" in choices else None
        if text is None:
            unknown.append(f"{package['name']} {package['version']} ({license or 'no license named'})")
        else:
            groups[" ".join(text.split())][1].append(f"{package['name']} {package['version']}")
    if unknown:
        sys.exit("No license text for: " + ", ".join(unknown))

    print("## Rust libraries inside the published servers\n")
    print("Made from Cargo's data when the servers were built. Their license texts follow the table.\n")
    print("| Library | Version | License | Authors | Source |\n| --- | --- | --- | --- | --- |")
    for p in found:
        authors = ", ".join(re.sub(r"\s*<[^>]*>", "", a) for a in p["authors"]).replace("|", "\\|")
        source = p["repository"] or p["homepage"] or f"https://crates.io/crates/{p['name']}"
        print(f"| {p['name']} | {p['version']} | {p['license'] or 'see below'} | {authors} | {source} |")
    for text, users in sorted(groups.values(), key=lambda g: (-len(g[1]), g[1])):
        print(f"\n### {', '.join(sorted(users))}\n\n{fenced(text)}", end="")
    print(f"\n### The Rust standard library\n\n{fenced(standard_library())}", end="")


main()
