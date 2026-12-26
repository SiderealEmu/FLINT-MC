#!/usr/bin/env python3
"""Compiles the code that the guides for plugin authors show, so that none of it is out of date.

    python3 tools/guide_code/check.py [rust] [js] [python] [java] [go] [csharp]

Without a language it takes all of them. It reads plugin-sdk/README.md, plugin-sdk/guide/*.md, the README of each language,
what the Rust SDK says about its own types, and the examples that are scripts in TypeScript. It needs
what the SDKs' own tests need: the packages of plugin-sdk/js, mypy and componentize-py for Python, and plugin-sdk/java and
plugin-sdk/csharp built once. Nothing is run.

Each block of code becomes a file of its own under plugin-sdk/target/guide-code, and its lines keep their numbers: an error
at `guide/blocks.md.115.rs:120` is about line 120 of guide/blocks.md.

What a block leaves out is filled in. Functions are put into the plugin, steps into a function, a chain of `.block(...)` is
hung on `Content::new()`, and names every reader understands (`player`, `pos`, see NAMES) are there by themselves. What else
a block needs stands before it, in a comment that a reader of the page does not see:

    <!-- code: let wagon: i32; self.coming: Option<u32>; const SHOP: &str = "shop" -->

`let name: Type` is something the reader has already, in any language. `self.name: Type` is a field of a plugin in Rust, and
all else is code of the block's language. A script of a Bedrock add-on has to be one of plugin-sdk/addons. Pictures and other files that are named need not be there.
"""

import json
import os
import pathlib
import re
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
SDK = ROOT / "plugin-sdk"
OUT = SDK / "target" / "guide-code"
CHAPTERS = [SDK / "README.md", *sorted((SDK / "guide").glob("*.md"))]

# What a name stands for where nobody says otherwise.
NAMES = {
    "player": "Player",
    "p": "Player",
    "entity": "Entity",
    "pos": "BlockPos",
    "corner": "BlockPos",
    "other_corner": "BlockPos",
    "otherCorner": "BlockPos",
    "at": "Location",
    "home": "Location",
    "location": "Location",
    "block": "String",
}

HEAD = """#![allow(warnings)]
pub fn any<T>() -> T {
    panic!()
}
macro_rules! include_bytes {
    ($path:literal) => {
        b"1234"
    };
}
macro_rules! include_str {
    ($path:literal) => {
        "1234"
    };
}
pub use std::collections::{BTreeMap, HashMap, HashSet};
"""

ITEM = re.compile(r"^(pub |use |impl\b|struct |enum |static |const |mod |trait |type |#!?\[|flint_plugin::\w+!|macro_rules!)")
FUNCTION = re.compile(r"^(?:pub )?fn (\w+)")


class Block:
    def __init__(self, file, line, code, needs):
        self.file = file
        self.line = line  # of the first line of code
        self.code = code
        self.needs = needs


def blocks(path, language):
    """The code of a chapter in a language, with what the comments before it say."""
    lines = path.read_text().split("\n")
    if path.suffix == ".rs":
        # What is written about the SDK's own types and functions. (`ignore`: for `cargo test`, which knows less than this.)
        lines = [found[1] if (found := re.match(r"^\s*//[/!] ?(.*)$", a)) else "" for a in lines]
        language = "ignore"
    needs, at = "", 0
    while at < len(lines):
        line = lines[at]
        if line.strip().startswith("<!-- code:"):
            first = at
            while "-->" not in lines[at]:
                at += 1
            needs = " ".join(a.strip() for a in lines[first : at + 1])[len("<!-- code:") :].split("-->")[0].strip()
        elif fence := re.match(r"^(\s*)```(\S*)", line):
            first = at + 1
            at += 1
            while not lines[at].strip().startswith("```"):
                at += 1
            if fence[2] == language:
                yield Block(path, first + 1, [a[len(fence[1]) :] for a in lines[first:at]], needs)
            needs = ""
        elif line.strip():
            needs = ""
        at += 1


def asked_of_plugins():
    """The names of the functions of `trait Plugin`."""
    source = (SDK / "src" / "lib.rs").read_text()
    body = source[source.index("pub trait Plugin: ") :]
    return set(re.findall(r"^    fn (\w+)", body[: body.index("\n}\n")], re.M))


def split_needs(needs):
    """(what the reader has already, fields of the plugin, Rust)."""
    have, fields, rest = {}, {}, []
    # At `;` outside of brackets.
    parts, deep, part = [], 0, ""
    for c in needs:
        deep += (c in "([{") - (c in ")]}")
        if c == ";" and deep == 0:
            parts.append(part.strip())
            part = ""
        else:
            part += c
            if c == "}" and deep == 0 and not part.lstrip().startswith(("let ", "self.", "const ", "static ", "use ")):
                parts.append(part.strip())
                part = ""
    parts.append(part.strip())
    for part in filter(None, parts):
        if found := re.match(r"^let (\w+): ([^=]+)$", part):
            have[found[1]] = found[2]
        elif found := re.match(r"^self\.(\w+): (.+)$", part):
            fields[found[1]] = found[2]
        else:
            rest.append(part if part.endswith("}") else part + ";")
    return have, fields, rest


def kind_of(first, text, asked, impls):
    """What stands at a place where a new thought may begin: its first line, and all up to the next."""
    if function := FUNCTION.match(first):
        if function[1] in asked and not impls:
            return "asked"
        return "own" if "self" in first or "Self" in first else "item"
    if ITEM.match(first):
        return "item"
    if first.startswith("."):
        return "chain"
    if re.match(r"^[A-Z]\w+(::\w+)+\(", first) and not re.sub(r"//[^\n]*", "", text).rstrip().endswith((";", "}")):
        return "value"
    return "steps"


def module(block, asked):
    """The block as a whole module: the same lines at the same numbers, and around them what it needs."""
    have, fields, items = split_needs(block.needs)
    code = list(block.code)
    text = "\n".join(code)
    bare = re.sub(r'"(?:[^"\\]|\\.)*"|//[^\n]*', '""', text)
    known = {**{n: t for n, t in NAMES.items() if re.search(rf"(?<![.\w]){n}\b(?!\s*:[^:])", bare)}, **have}
    lets = " ".join(f"let mut {n}: {t} = crate::any();" for n, t in known.items())
    before = [] if "flint_plugin::prelude::*" in text else ["use flint_plugin::prelude::*; use flint_plugin::{error, info, warn}; use crate::*;"]
    before += items
    plugin = re.search(r"^impl Plugin for (\w+)", text, re.M)
    made = re.search(r"\bOk\(([A-Z]\w+)(?: \{|::default|\))", text)  # as `enable` makes it
    name = plugin[1] if plugin else made[1] if made and made[1] != "Self" else "Shown"
    if not re.search(rf"^(pub )?struct {name}\b", text, re.M):
        inside = f" {{ {', '.join(f'{n}: {t}' for n, t in fields.items())} }}" if fields else ";"
        before.append(f"struct {name}{inside} impl Default for {name} {{ fn default() -> {name} {{ crate::any() }} }}")

    # Where new thoughts begin: at lines that are not indented, after an empty line or a comment.
    tops = [i for i, a in enumerate(code) if a and not a[0].isspace() and not a.startswith(("//", "}", ")", "]"))]
    starts = [i for i in tops if i == tops[0] or not code[i - 1].strip() or code[i - 1].startswith(("//", "}")) or FUNCTION.match(code[i])]
    enables = "fn enable() -> Result<Self, String> { crate::any() }"
    # What is written about a function goes with it.
    starts = [next(j for j in range(i, -1, -1) if j == 0 or not code[j - 1].startswith(("///", "#["))) for i in starts]
    shut, was = "", None
    for n, i in enumerate(starts):
        end = starts[n + 1] if n + 1 < len(starts) else len(code)
        first = next(a for a in code[i:end] if not a.startswith(("//", "#[")))
        kind = kind_of(first, "\n".join(code[i:end]), asked, bool(plugin))
        if kind == was and kind in ("steps", "asked", "own"):
            continue
        shown = f"{shut}impl {name} {{ fn shown_{i}(&mut self)"
        opened, closed = {
            "item": (shut, ""),
            "asked": (f"{shut}impl Plugin for {name} {{ {'' if 'fn enable(' in text or 'fn enable(' in shut else enables} ", "} "),
            "own": (f"{shut}impl {name} {{ ", "} "),
            "chain": (f"{shown} {{ {lets} let _ = Content::new()", "; } } "),
            "value": (f"{shown} {{ {lets} let _ = ", "; } } "),
            "steps": (f"{shown} -> Result<(), String> {{ {lets} ", "; Ok(()) } } "),
        }[kind]
        code[i] = opened + code[i]
        shut, was = closed, kind
    if plugin and "fn enable(" not in text:
        at = next(i for i, a in enumerate(code) if "impl Plugin for " in a)
        code[at] += " " + enables
    if not plugin and "impl Plugin for " not in "".join(code):
        before.append(f"impl Plugin for {name} {{ {enables} }}")
    return "\n" * (block.line - 2) + " ".join(before) + "\n" + "\n".join(code) + "\n" + shut + "\n"


def rust():
    asked = asked_of_plugins()
    source = fresh("rust/src")
    root, count = [HEAD], 0
    for path in [*CHAPTERS, *sorted((SDK / "src").glob("*.rs"))]:
        chapter = path.relative_to(SDK).as_posix()
        for block in blocks(path, "rust"):
            file = f"{chapter}.{block.line}.rs"
            (source / file).parent.mkdir(exist_ok=True)
            (source / file).write_text(module(block, asked))
            root.append(f'#[path = "{file}"]\nmod {re.sub(r"[^a-z0-9]", "_", chapter.lower())}_{block.line};\n')
            count += 1
    (source / "lib.rs").write_text("".join(root))
    crate = source.parent
    (crate / "Cargo.toml").write_text(
        '[package]\nname = "guide-code"\nversion = "0.0.0"\nedition = "2024"\n\n'
        f'[dependencies]\nflint-plugin = {{ path = "{SDK.as_posix()}" }}\n\n[workspace]\n'
    )
    shutil.copy(SDK / "Cargo.lock", crate / "Cargo.lock")
    run(["cargo", "check", "--quiet", "--target", "wasm32-wasip2", "--target-dir", str(SDK / "target")], crate)
    return count


def javascript():
    sdk = SDK / "js"
    types = (sdk / "flint-plugin.d.ts").read_text()
    values = set(re.findall(r"^export (?:const|function|class) (\w+)", types, re.M))
    named = set(re.findall(r"^export (?:interface|type|class) (\w+)", types, re.M))
    out = fresh("js")
    count = 0
    for path in [*CHAPTERS, sdk / "README.md"]:
        for block in blocks(path, "js"):
            have, _, rest = split_needs(block.needs)
            code = list(block.code)
            text = "\n".join(code)
            if "'@minecraft/" in text:
                # (An add-on's script: those types are Mojang's. It is a file of an example, and the example's tests run it.)
                if not any(f.read_text().rstrip() == text.rstrip() for f in (SDK / "addons").rglob("*.js")):
                    sys.exit(f"{path.name}:{block.line}: this is not what a script of an add-on in plugin-sdk/addons says")
                continue
            if code[0].startswith("commands: {"):
                code[0] = "export default plugin({" + code[0]
                code[code.index("}")] = "} })"
            known = {**{n: t for n, t in NAMES.items() if re.search(rf"(?<![.\w]){n}\b(?! *[:=(]|\) *(?:=>|:|{{))", text) and f"const {n} " not in text}, **have}
            before = [f"import {{ {', '.join(sorted(values))} }} from 'flint-plugin';"] if "import " not in text else []
            before += [f"import type {{ {a} }} from 'flint-plugin';" for a in sorted(set(re.findall(r"\w+", " ".join(known.values()))) & named)]
            before += [f"let {n}: {t};" for n, t in known.items()] + rest + ["export {};"]
            file = out / f"{path.relative_to(SDK).as_posix().replace('/', '_')}.{block.line}.ts"
            file.write_text("\n" * (block.line - 2) + " ".join(before) + "\n" + "\n".join(code) + "\n")
            count += 1
    options = {"noEmit": True, "strict": False, "target": "es2023", "lib": ["es2023"], "module": "esnext", "moduleResolution": "bundler", "types": []}
    options["paths"] = {"flint-plugin": [str(sdk / "flint-plugin.d.ts")]}
    (out / "tsconfig.json").write_text(json.dumps({"compilerOptions": options, "include": ["*.ts", str(sdk / "files.d.ts")]}))
    tsc = ["node", str(sdk / "node_modules/typescript/bin/tsc"), "-p"]
    run([*tsc, "."], out)
    # The scripts in TypeScript among the examples, as an editor sees them in a plugins folder, and more strictly.
    plugins = fresh("scripts")
    (plugins / "flint-plugin.d.ts").write_text(run(["node", "-e", "import('./scripts/types.mjs').then(m => process.stdout.write(m.scriptTypes()))"], sdk))
    (plugins / "jsconfig.json").write_text((sdk / "scripts/jsconfig.json").read_text().replace('"strict": false', '"strict": true'))
    for script in (sdk / "examples").glob("*.ts"):
        shutil.copy(script, plugins)
        shutil.copytree(script.with_suffix(""), plugins / script.stem)
    run([*tsc, "jsconfig.json"], plugins)
    return count


def python():
    sdk = SDK / "python"
    out = fresh("python")
    count = 0
    for path in [*CHAPTERS, sdk / "README.md"]:
        for block in blocks(path, "python"):
            have, _, rest = split_needs(block.needs)
            code = list(block.code)
            text = "\n".join(code)
            # What a block brings in itself is not brought in for it: so it is seen whether anything is missing.
            before = ["import asyncio, math", "from typing import Any", "from flint_plugin.types import Player, BlockPos, Location"]
            if "from flint_plugin import" not in text:
                before += ["from flint_plugin import *", "from flint_plugin.types import *"]
            known = {**{n: t for n, t in NAMES.items() if t != "String" and re.search(rf"(?<![.\w]){n}\b(?! *[:=(]|\) *(?:=>|:|{{))", text) and f"def {n}(" not in text}, **have}
            before += [f"{n}: {t}" for n, t in known.items()] + [a.rstrip(";") for a in rest]
            inside = "async def " not in text and re.search(r"^\s*await ", text, re.M)
            code = ["async def shown():" if inside else "", *(f" {a}" if inside else a for a in code)]
            file = out / f"{path.relative_to(SDK).as_posix().replace('/', '_').replace('.', '_')}_{block.line}.py"
            file.write_text("\n" * (block.line - 3) + "; ".join(before) + "\n" + "\n".join(code) + "\n")
            count += 1
    path = {**os.environ, "PYTHONPATH": str(sdk), "MYPYPATH": str(sdk)}
    run([sys.executable, "-c", "from flint_plugin_build import build; build.write_types()"], sdk, env=path)
    run([sys.executable, "-m", "mypy", "--check-untyped-defs", "--follow-imports=silent", "--no-incremental", "."], out, env=path)
    return count


def put_together(block, member, steps, steps_end):
    """The lines of a block in a language with braces: what `member` does not match stands in a function of its own."""
    code = list(block.code)
    tops = [i for i, a in enumerate(code) if a and not a[0].isspace() and not a.startswith(("//", "}", ")", "]"))]
    was, shut = None, ""
    for i in tops:
        if was is not None and code[i - 1].strip():
            continue  # it goes on
        kind = bool(member.match(code[i]))
        if kind != was:
            code[i] = shut + ("" if kind else steps.replace("shown", f"shown_{i}")) + code[i]
            was, shut = kind, "" if kind else steps_end
    return "\n".join(code) + "\n" + shut


def known_in(block, text, declared):
    """What the reader has already, by the names in the text that nothing there declares."""
    have, _, rest = split_needs(block.needs)
    known = {n: t for n, t in NAMES.items() if re.search(rf"(?<![.\w\"]){n}\b(?!\"| *=>| *->)", text) and not re.search(declared.replace("NAME", n), text)}
    return {**known, **have}, rest


def java():
    sdk = SDK / "java" / "sdk"
    out = fresh("java")
    files = []
    for path in [*CHAPTERS, SDK / "java" / "README.md"]:
        for block in blocks(path, "java"):
            text = "\n".join(block.code)
            known, rest = known_in(block, text, r"[A-Z]\w* NAME\b|\bNAME ->")
            folder = out / f"{path.relative_to(SDK).as_posix().replace('/', '_')}.{block.line}"
            folder.mkdir()
            if whole := re.search(r"^(?:public )?class (\w+)", text, re.M):
                file, made, before = folder / f"{whole[1]}.java", text, ""
            else:
                file = folder / "Shown.java"
                lets = " ".join(f"{t} {n} = any();" for n, t in known.items())
                made = put_together(block, re.compile(r"@|public |private |static "), f"void shown() throws Exception {{ {lets} ", "} ") + "}\n"
                before = f"package guide_{block.line}; import flint.*; class Shown extends Plugin {{ static <T> T any() {{ return null; }} {' '.join(rest)}"
            file.write_text("\n" * (block.line - 2) + before + "\n" + made + "\n")
            files.append(str(file))
    env = {n: v for n, v in os.environ.items() if n not in ("JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS")}
    run(["javac", "-proc:none", "-cp", str(sdk / "build/classes/java/main"), "-d", str(out / "made"), *files], out, env=env)
    return len(files)


def go():
    sdk = SDK / "go"
    out = fresh("go")
    module = re.search(r"^module (\S+)", (sdk / "go.mod").read_text(), re.M)[1]
    (out / "go.mod").write_text(f"module guide\n\ngo 1.24\n\nrequire {module} v0.0.0\n\nreplace {module} => {sdk.as_posix()}\n")
    count = 0
    for path in [*CHAPTERS, sdk / "README.md"]:
        for block in blocks(path, "go"):
            text = "\n".join(block.code)
            folder = out / f"{path.relative_to(SDK).as_posix().replace('/', '_').lower()}_{block.line}"
            folder.mkdir()
            for named in re.findall(r"^//go:embed (\S+)", text, re.M):
                (folder / named).write_text("1234")
            before = ""
            if not text.startswith("package "):
                known, rest = known_in(block, text, r"\bNAME(, \w+)* :=|\(NAME ")
                lets = "".join(f"var {n} {t if t[0] in '[mis' else 'flint.' + t}; _ = {n}; " for n, t in known.items() if t != "String")
                # (Go wants everything used.)
                used = sorted(set(re.findall(r"\w+", " ".join(re.findall(r"^(\w+(?:, \w+)*) :=", text, re.M)))) - {"_"})
                steps_end = f"; {' '.join(f'_ = {n};' for n in used)} return nil }}; "
                text = put_together(block, re.compile(r"func |var |type "), f"func shown() error {{ {lets}", steps_end)
                before = f'package main; import "{module}/flint"; ' + ('import "fmt"; ' if "fmt." in text else "") + "func main() {}; " + " ".join(rest)
            (folder / "shown.go").write_text("\n" * (block.line - 2) + before + "\n" + text + "\n")
            count += 1
    run(["go", "vet", "-unreachable=false", "./..."], out)
    return count


def csharp():
    sdk = SDK / "csharp"
    out = fresh("csharp")
    count = 0
    for path in [*CHAPTERS, sdk / "README.md"]:
        for block in blocks(path, "csharp"):
            text = "\n".join(block.code)
            before = ""
            if not re.search(r"^(public |sealed )*class ", text, re.M):
                known, rest = known_in(block, text, r"\bvar NAME\b")
                lets = " ".join(f"{t} {n} = default!;" for n, t in known.items())
                member = re.compile(r"\[|public |private |static ")
                text = put_together(block, member, f"async Task shown() {{ {lets} ", "} ") + "}\n"
                before = f"class Shown : Plugin {{ {' '.join(rest)}"
            name = f"{path.relative_to(SDK).as_posix().replace('/', '_')}.{block.line}"
            before = f"namespace {re.sub(r'[^a-zA-Z]', '_', name)}{block.line}; {before}"
            (out / f"{name}.cs").write_text("\n" * (block.line - 2) + before + "\n" + text + "\n")
            count += 1
    (out / "guide.csproj").write_text(
        '<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><TargetFramework>net10.0</TargetFramework><Nullable>enable</Nullable>'
        "<ImplicitUsings>enable</ImplicitUsings><NoWarn>$(NoWarn);CS1998;CS0169;CS0219;CS0649</NoWarn></PropertyGroup><ItemGroup>"
        f'<ProjectReference Include="{sdk.as_posix()}/sdk/Flint.Plugin.csproj" /><Using Include="Flint" /></ItemGroup></Project>\n'
    )
    run(["dotnet", "build", "--nologo", "-v", "quiet"], out)
    return count


def fresh(name):
    """An empty folder of that name."""
    folder = OUT / name
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    return folder


class Wrong(Exception):
    pass


def run(command, folder, **more):
    done = subprocess.run(command, cwd=folder, capture_output=True, text=True, **more)
    if done.returncode:
        raise Wrong(done.stdout + done.stderr)
    return done.stdout


LANGUAGES = {"rust": rust, "js": javascript, "python": python, "java": java, "go": go, "csharp": csharp}

if __name__ == "__main__":
    wrong = False
    for language in sys.argv[1:] or LANGUAGES:
        try:
            print(f"{language}: all {LANGUAGES[language]()} pieces of the guide's code compile.")
        except Wrong as why:
            wrong = True
            print(f"{why}\n{language}: see above. (What a piece needs can be said before it: tools/guide_code/check.py.)", file=sys.stderr)
    sys.exit(1 if wrong else 0)
