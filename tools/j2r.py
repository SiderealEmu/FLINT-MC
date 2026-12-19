#!/usr/bin/env python3
"""Rough Java -> Rust converter for vanilla structure piece code (StructurePiece subclasses).

Usage: tools/j2r.py VanillaFile.java > out.rs.txt

It rewrites the common idioms (block states, setValue chains, StructurePiece helpers, for
loops, locals, camelCase fields) so a piece's postProcess can be pasted into a Rust impl and
finished by hand. The output is a starting point, not compilable code.
"""
import re
import sys

LOOT = {}
try:
    for m in re.finditer(r'ResourceKey<LootTable> ([A-Z0-9_]+) = register\("([^"]+)"\)',
                         open('/tmp/vanilla/allsrc/net/minecraft/world/level/storage/loot/BuiltInLootTables.java').read()):
        LOOT[m.group(1)] = 'minecraft:' + m.group(2)
except OSError:
    pass

COLORED = {'DYED_TERRACOTTA': 'terracotta', 'WOOL': 'wool', 'STAINED_GLASS': 'stained_glass', 'STAINED_GLASS_PANE': 'stained_glass_pane',
           'CARPET': 'carpet', 'CONCRETE': 'concrete', 'CONCRETE_POWDER': 'concrete_powder', 'GLAZED_TERRACOTTA': 'glazed_terracotta',
           'BED': 'bed', 'BANNER': 'banner', 'WALL_BANNER': 'wall_banner', 'CANDLE': 'candle', 'SHULKER_BOX': 'shulker_box'}


def snake(s):
    s = re.sub(r'([a-z0-9])([A-Z])', r'\1_\2', s)
    return s.lower()


def value(v):
    v = v.strip()
    m = re.fullmatch(r'Direction\.(\w+)', v)
    if m:
        return m.group(1).lower()
    m = re.fullmatch(r'Direction\.Axis\.(\w+)', v)
    if m:
        return m.group(1).lower()
    m = re.fullmatch(r'[A-Z]\w*\.([A-Z_0-9]+)', v)
    if m:
        return m.group(1).lower()
    if v in ('true', 'false') or re.fullmatch(r'-?\d+', v):
        return v
    return None


def split_args(s):
    out, depth, cur = [], 0, ''
    for ch in s:
        if ch in '([{':
            depth += 1
        elif ch in ')]}':
            depth -= 1
        if ch == ',' and depth == 0:
            out.append(cur)
            cur = ''
        else:
            cur += ch
    if cur.strip():
        out.append(cur)
    return [a.strip() for a in out]


def match_paren(s, i):
    """Index of the ')' matching s[i] == '('."""
    depth = 0
    for j in range(i, len(s)):
        if s[j] == '(':
            depth += 1
        elif s[j] == ')':
            depth -= 1
            if depth == 0:
                return j
    return -1


def states(src):
    """Blocks.X.defaultBlockState().setValue(...)... -> bs!("x[p=v]") or with_prop chains."""
    out = ''
    i = 0
    pat = re.compile(r'Blocks\.([A-Z0-9_]+)(?:\.([a-z_]+)\(\))?\s*\.defaultBlockState\(\)')
    while True:
        m = pat.search(src, i)
        if not m:
            out += src[i:]
            return out
        out += src[i:m.start()]
        name = m.group(1).lower()
        if m.group(2):
            name = snake(m.group(2)) + '_' + COLORED.get(m.group(1), name)
        props, dyn = [], []
        j = m.end()
        while True:
            k = re.match(r'\s*\.setValue\(', src[j:])
            if not k:
                break
            open_i = j + k.end() - 1
            close = match_paren(src, open_i)
            args = split_args(src[open_i + 1:close])
            pname = snake(args[0].split('.')[-1]).lower()
            v = value(args[1])
            if v is None or dyn:
                dyn.append((pname, args[1]))
            else:
                props.append(f'{pname}={v}')
            j = close + 1
        expr = f'bs!("{name}' + (f'[{",".join(props)}]' if props else '') + '")'
        for p, v in dyn:
            expr = f'with_prop({expr}, "{p}", {v})'
        out += expr
        i = j


def set_values(src):
    """var.setValue(P.X, v) on variables -> with_prop(var, "x", "v")."""
    pat = re.compile(r'(\b[a-zA-Z_][\w]*(?:\([^()]*\))?)\s*\.setValue\(')
    while True:
        m = pat.search(src)
        if not m:
            return src
        open_i = m.end() - 1
        close = match_paren(src, open_i)
        args = split_args(src[open_i + 1:close])
        pname = snake(args[0].split('.')[-1]).lower()
        v = value(args[1])
        vexpr = f'"{v}"' if v is not None else f'{args[1]}.name()'
        src = src[:m.start()] + f'with_prop({m.group(1)}, "{pname}", {vexpr})' + src[close + 1:]


HELPERS = [
    (r'this\.placeBlock\(\s*level,\s*', 'b.place(w, '),
    (r'this\.generateBox\(\s*level,\s*chunkBB,\s*', 'b.fill(w, cbb, '),
    (r'this\.generateAirBox\(\s*level,\s*chunkBB,\s*', 'b.air_box(w, cbb, '),
    (r'this\.generateMaybeBox\(\s*level,\s*chunkBB,\s*random,\s*', 'b.maybe_fill(w, cbb, r, '),
    (r'this\.maybeGenerateBlock\(\s*level,\s*chunkBB,\s*random,\s*', 'b.maybe_place(w, cbb, r, '),
    (r'this\.generateUpperHalfSphere\(\s*level,\s*chunkBB,\s*', 'b.upper_half_sphere(w, cbb, '),
    (r'this\.fillColumnDown\(\s*level,\s*', 'b.fill_column_down(w, '),
    (r'this\.createChest\(\s*level,\s*chunkBB,\s*random,\s*', 'b.create_chest(w, cbb, r, '),
    (r'this\.createDispenser\(\s*level,\s*chunkBB,\s*random,\s*', 'b.create_dispenser(w, cbb, r, '),
    (r'this\.getBlock\(\s*level,\s*', 'b.get(w, '),
    (r'this\.isInterior\(\s*level,\s*', 'b.is_interior(w, '),
    (r'this\.getWorldPos\(', 'b.world_pos('),
    (r'this\.getWorldX\(', 'b.world_x('),
    (r'this\.getWorldY\(', 'b.world_y('),
    (r'this\.getWorldZ\(', 'b.world_z('),
    (r'this\.boundingBox\.(min|max)([XYZ])\(\)', lambda m: f'b.bb.{m.group(1)}_{m.group(2).lower()}'),
    (r'this\.boundingBox', 'b.bb'),
    (r'this\.genDepth', 'b.gen_depth'),
    (r'this\.getOrientation\(\)', 'b.orientation()'),
    (r'(\w+)\.(min|max)([XYZ])\(\)', lambda m: f'{m.group(1)}.{m.group(2)}_{m.group(3).lower()}'),
    (r'(\w+)\.get([XYZ])\(\)', lambda m: f'{m.group(1)}.{m.group(2).lower()}'),
    (r'random\.nextFloat\(\)', 'r.next_float()'),
    (r'random\.nextDouble\(\)', 'r.next_double()'),
    (r'random\.nextBoolean\(\)', 'r.next_bool()'),
    (r'random\.nextInt\(([^,()]*(?:\([^()]*\))?[^,()]*)\)', r'r.next_int_bound(\1)'),
    (r'random\.nextInt\(', 'r.next_int_between_excl('),
    (r'level\.getRandom\(\)', 'w.random'),
    (r'BuiltInLootTables\.([A-Z0-9_]+)', lambda m: '"' + LOOT.get(m.group(1), m.group(1)) + '"'),
    (r'Direction\.(NORTH|SOUTH|EAST|WEST|UP|DOWN)\b', lambda m: 'Dir::' + m.group(1).capitalize()),
    (r'chunkBB', 'cbb'),
    (r'\bthis\.', 'self.'),
    (r'\bfinal\s+', ''),
    (r'\.isAir\(\)', '.is_air()'),
]


def loops(src):
    def repl(m):
        var, start, op, end, step = m.group(1), m.group(2), m.group(3), m.group(5), m.group(7)
        rng = '..=' if op == '<=' else '..'
        if m.group(6) == '++':
            return f'for {var} in {start}{rng}{end} {{'
        return f'for {var} in ({start}{rng}{end}).step_by(({step}) as usize) {{'
    src = re.sub(r'for \(int (\w+) = ([^;]+); \1 (<=|<) ((.+?)); \1(\+\+| \+= (.+?))\) \{',
                 lambda m: repl(type('M', (), {'group': lambda s, i: [None, m.group(1), m.group(2), m.group(3), None, m.group(4), m.group(6) if m.group(6) == '++' else '+=', m.group(7)][i]})()), src)
    src = re.sub(r'for \((\w+) (\w+) : ([^)]+)\) \{', r'for \2 in \3 {', src)
    return src


def locals_(src):
    src = re.sub(r'\b(?:BlockState|int|float|double|boolean|long|BlockPos(?:\.MutableBlockPos)?|Direction|BoundingBox|var|RandomSource)\s+(\w+)\s*=', r'let mut \1 =', src)
    src = re.sub(r'\bif \((.*)\) \{', r'if \1 {', src)
    src = re.sub(r'\} else if \((.*)\) \{', r'} else if \1 {', src)
    src = re.sub(r'\bwhile \((.*)\) \{', r'while \1 {', src)
    return src


def fields(src):
    src = re.sub(r'self\.([a-z]\w*)', lambda m: 'self.' + snake(m.group(1)), src)
    # camelCase locals -> snake_case
    for name in set(re.findall(r'let mut ([a-z]\w*[A-Z]\w*)', src)):
        src = re.sub(r'\b' + name + r'\b', snake(name), src)
    return src


def selectors(src):
    """generateBox(..., skipAir, random, SELECTOR) -> fill_with(..., r, &mut selector)."""
    out = ''
    i = 0
    while True:
        k = src.find('b.fill(w, cbb, ', i)
        if k < 0:
            return out + src[i:]
        open_i = k + len('b.fill')
        close = match_paren(src, open_i)
        args = split_args(src[open_i + 1:close])
        if len(args) == 11 and args[-2] in ('random', 'r'):
            sel = snake(args[-1].replace('STONE_SELECTOR', 'StoneSelector').replace('SELECTOR', 'Selector')).lower()
            out += src[i:k] + 'b.fill_with(' + ', '.join(args[:-2] + ['r', '&mut ' + sel]) + ')'
        else:
            out += src[i:close + 1]
        i = close + 1


def convert(src):
    src = states(src)
    src = set_values(src)
    for p, r in HELPERS:
        src = re.sub(p, r, src)
    src = selectors(src)
    src = loops(src)
    src = locals_(src)
    src = fields(src)
    src = re.sub(r'\(float\)', '', src)
    src = re.sub(r'(\d+\.\d+)F\b', r'\1', src)
    src = re.sub(r'(\d+)L\b', r'\1', src)
    src = re.sub(r'\b(-?\d+)\.0F\b', r'\1.0', src)
    return src


if __name__ == '__main__':
    print(convert(open(sys.argv[1]).read()))
