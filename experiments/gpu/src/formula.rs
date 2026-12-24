//! The exported density functions, read back, and turned into WGSL.

use serde_json::Value;
use std::collections::HashMap;
use std::fmt::Write;
use std::rc::Rc;

pub struct Layer {
    pub perms: Vec<u8>,
    pub off: [f64; 3],
    pub fudge: Option<f64>,
    pub freq: f64,
    pub amp: f32,
}

pub enum Curve {
    Const(f32),
    Multi { coord: usize, locs: Vec<f32>, values: Vec<Curve>, ders: Vec<f32> },
}

pub enum Node {
    Const(f32),
    Noise(usize, f64, f64),
    NoiseXz(F, F, usize, f64, f64),
    ShiftB(usize),
    /// A formula of one value, `v` standing for it.
    Map(F, String),
    /// Of two: `a` and `b`.
    Two(F, F, &'static str),
    Lerp(F, F, F),
    RangeChoice(F, f32, f32, F, F),
    Select(F, Vec<f32>, Vec<F>),
    Cache(F),
    UpscaleNearest(F, [i32; 3]),
    /// Straight lines between the corners along every axis.
    Upscale(F, [i32; 3], [String; 3]),
    /// The same everywhere along Y (the value there does not matter to what is inside).
    Flat(F),
    /// Along X or Z.
    Same(F),
    Top { density: F, upper: F, lower: i32, cell: i32 },
    Spline(Rc<Curve>, Vec<F>),
    Gradient(char, i32, i32, i32, f32, f32),
}
pub type F = Rc<Node>;

pub fn f32_of(v: &Value) -> f32 {
    f32::from_bits(v.as_u64().unwrap() as u32)
}
pub fn f64_of(v: &Value) -> f64 {
    f64::from_bits(u64::from_str_radix(v.as_str().unwrap(), 16).unwrap())
}

pub fn lit(v: f32) -> String {
    // Shortest digits that read back as the same float.
    format!("{v:?}f")
}

fn curve(v: &Value) -> Curve {
    match v.as_array() {
        None => Curve::Const(f32_of(v)),
        Some(a) => Curve::Multi {
            coord: a[0].as_u64().unwrap() as usize,
            locs: a[1].as_array().unwrap().iter().map(f32_of).collect(),
            values: a[2].as_array().unwrap().iter().map(curve).collect(),
            ders: a[3].as_array().unwrap().iter().map(f32_of).collect(),
        },
    }
}

pub fn read(v: &Value, caches: &mut HashMap<usize, F>) -> F {
    let a = v.as_array().unwrap();
    let mut sub = |i: usize| read(&a[i], caches);
    let c = |i: usize| lit(f32_of(&a[i]));
    let int = |v: &Value| v.as_i64().unwrap() as i32;
    let cell = |v: &Value| -> [i32; 3] { std::array::from_fn(|i| int(&v[i])) };
    Rc::new(match a[0].as_str().unwrap() {
        "Const" => Node::Const(f32_of(&a[1])),
        "Noise" => Node::Noise(a[1].as_u64().unwrap() as usize, f64_of(&a[2]), f64_of(&a[3])),
        "NoiseXz" => Node::NoiseXz(sub(1), sub(2), a[3].as_u64().unwrap() as usize, f64_of(&a[4]), f64_of(&a[5])),
        "ShiftB" => Node::ShiftB(a[1].as_u64().unwrap() as usize),
        "Abs" => Node::Map(sub(1), "abs(v)".into()),
        "Square" => Node::Map(sub(1), "v * v".into()),
        "Cube" => Node::Map(sub(1), "v * v * v".into()),
        "Negate" => Node::Map(sub(1), "-v".into()),
        "Reciprocal" => Node::Map(sub(1), "1.0 / v".into()),
        "Squeeze" => Node::Map(sub(1), "squeeze(v)".into()),
        "LeakyRelu" => Node::Map(sub(1), format!("select(v * {}, v, v > 0.0)", c(2))),
        "ConstAdd" => Node::Map(sub(1), format!("v + {}", c(2))),
        "ConstSub" => Node::Map(sub(1), format!("{} - v", c(2))),
        "ConstMul" => Node::Map(sub(1), format!("v * {}", c(2))),
        "ConstDiv" => Node::Map(sub(1), format!("{} / v", c(2))),
        "ConstMin" => Node::Map(sub(1), format!("min(v, {})", c(2))),
        "ConstMax" => Node::Map(sub(1), format!("max(v, {})", c(2))),
        "Clamp" => Node::Map(sub(1), format!("clamp(v, {}, {})", c(2), c(3))),
        "Add" => Node::Two(sub(1), sub(2), "a + b"),
        "Sub" => Node::Two(sub(1), sub(2), "a - b"),
        "Mul" => Node::Two(sub(1), sub(2), "a * b"),
        "Div" => Node::Two(sub(1), sub(2), "a / b"),
        "Min" => Node::Two(sub(1), sub(2), "min(a, b)"),
        "Max" => Node::Two(sub(1), sub(2), "max(a, b)"),
        "Lerp" => Node::Lerp(sub(1), sub(2), sub(3)),
        "RangeChoice" => Node::RangeChoice(sub(1), f32_of(&a[2]), f32_of(&a[3]), sub(4), sub(5)),
        "Select" => {
            let input = sub(1);
            let all = a[3].as_array().unwrap().iter().map(|v| read(v, caches)).collect();
            Node::Select(input, a[2].as_array().unwrap().iter().map(f32_of).collect(), all)
        }
        "Cache" => {
            let id = a[1].as_u64().unwrap() as usize;
            if a.len() == 3 {
                let f = read(&a[2], caches);
                caches.insert(id, Rc::new(Node::Cache(f)));
            }
            return caches[&id].clone();
        }
        "UpscaleNearest" => Node::UpscaleNearest(sub(1), cell(&a[2])),
        "Upscale" => Node::Upscale(sub(1), cell(&a[2]), std::array::from_fn(|i| a[3][i].as_str().unwrap().to_string())),
        "SliceY" => Node::Flat(sub(1)),
        "SliceX" | "SliceZ" | "SliceXz" => Node::Same(sub(1)),
        "FindTopSurface" => Node::Top { density: sub(1), upper: sub(2), lower: int(&a[3]), cell: int(&a[4]) },
        "Spline" => {
            let coords = a[2].as_array().unwrap().iter().map(|v| read(v, caches)).collect();
            Node::Spline(Rc::new(curve(&a[1])), coords)
        }
        "Gradient" => Node::Gradient(a[1].as_str().unwrap().chars().next().unwrap(), int(&a[2]), int(&a[3]), int(&a[4]), f32_of(&a[5]), f32_of(&a[6])),
        other => panic!("{other}"),
    })
}

/// The points one pass of the GPU works out: a grid of blocks. The corner is that of the tile
/// (`Tile`) plus `from` for X and Z, and a height of the world for Y.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Grid {
    pub from: [i32; 3],
    pub step: [i32; 3],
    pub size: [i32; 3],
}

impl Grid {
    pub fn points(&self) -> usize {
        self.size.iter().product::<i32>() as usize
    }
}

/// One pass: a formula at the points of a grid. Its values go to `at` in `vals`, along Y
/// first, then Z, then X, as on the CPU.
pub struct Pass {
    pub grid: Grid,
    pub at: usize,
    pub code: String,
    /// A noise for every point instead: what `noise_job` or `place_job` wants to know. (The
    /// shaders of formulas then hold no noise, which a driver would copy into each place that
    /// asks for one: with that, building them took minutes.)
    pub job: Option<Job>,
    /// Passes of one level need nothing of each other.
    pub level: usize,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Job {
    pub words: Vec<u32>,
    /// Moved by two other values (`NoiseXz`).
    pub moved: bool,
    key: (usize, u64, u64, Vec<usize>),
}
pub const JOB: usize = 16;

/// A table of places along the three axes, for a noise on a grid: made anew for each tile.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tables {
    pub noise: usize,
    pub grid: Grid,
    pub xz: f64,
    pub y: f64,
    /// `ShiftB`: the noise's X is the world's Z, its Y the world's X.
    pub turned: bool,
    /// The noise is read at places of its own: only the table of Y is needed.
    pub only_y: bool,
    /// Where its layers begin in `layers`.
    pub layers: usize,
    /// Where its three tables of the first layer begin in `axis`, and how far on the next is.
    pub axis: usize,
}

impl Tables {
    pub fn counts(&self) -> [usize; 3] {
        let s = self.grid.size.map(|v| v as usize);
        if self.turned {
            [s[2], s[0], 1]
        } else if self.only_y {
            [0, s[1], 0]
        } else {
            s
        }
    }
}

pub const LAYER: usize = 11;

#[derive(Default)]
pub struct Program {
    pub noises: Vec<Vec<Layer>>,
    pub passes: Vec<Pass>,
    pub tables: Vec<Tables>,
    pub vals: usize,
    pub axis: usize,
    pub layers: usize,
    pub functions: String,
    pub known: HashMap<(*const Node, Grid), usize>,
    pub curves: HashMap<*const Curve, String>,
    pub names: usize,
    /// Keeps what `known` and `curves` point at.
    pub kept: Vec<F>,
}

struct Scope {
    grid: Grid,
    level: usize,
    out: String,
    /// The values known at this point of the code, innermost last.
    known: Vec<(*const Node, String)>,
    /// The index along Y, and the height, as the code has them.
    iy: String,
    by: String,
}

fn floor_to(v: i32, cell: i32) -> i32 {
    v.div_euclid(cell) * cell
}

impl Program {
    fn name(&mut self) -> String {
        self.names += 1;
        format!("t{}", self.names)
    }

    /// Whether working it out again costs a noise or a curve.
    fn dear(f: &Node) -> bool {
        match f {
            Node::Const(_) | Node::Gradient(..) => false,
            Node::Map(a, _) | Node::Flat(a) | Node::Same(a) | Node::Cache(a) => Self::dear(a),
            Node::Two(a, b, _) => Self::dear(a) || Self::dear(b),
            _ => true,
        }
    }

    /// The pass that works `f` out on `grid`: where its values are, and its level.
    pub fn pass(&mut self, f: &F, grid: Grid) -> (usize, usize) {
        let mut f = f;
        while let Node::Cache(i) | Node::Flat(i) | Node::Same(i) = &**f {
            f = i;
        }
        if let Some(&i) = self.known.get(&(Rc::as_ptr(f), grid)) {
            return (self.passes[i].at, self.passes[i].level);
        }
        let mut s = Scope { grid, level: 0, out: String::new(), known: Vec::new(), iy: "i.y".into(), by: "by".into() };
        let v = self.value(f, &mut s);
        let at = self.vals;
        self.vals += grid.points();
        let g = grid;
        let code = format!(
            "  let bx = tile.x + ({}) + i32(i.x) * {};\n  let by = ({}) + i32(i.y) * {};\n  let bz = tile.y + ({}) + i32(i.z) * {};\n{}  vals[{at}u + i.y + (i.z + i.x * {}u) * {}u] = {v};\n",
            g.from[0], g.step[0], g.from[1], g.step[1], g.from[2], g.step[2], s.out, g.size[2], g.size[1]
        );
        self.passes.push(Pass { grid, at, code, level: s.level, job: None });
        self.known.insert((Rc::as_ptr(f), grid), self.passes.len() - 1);
        self.kept.push(f.clone());
        (at, s.level)
    }

    fn tables(&mut self, noise: usize, grid: Grid, xz: f64, y: f64, turned: bool, only_y: bool) -> usize {
        let mut t = Tables { noise, grid, xz, y, turned, only_y, layers: 0, axis: 0 };
        if let Some(k) = self.tables.iter().find(|k| Tables { layers: 0, axis: 0, ..**k } == t) {
            return k.layers;
        }
        t.layers = self.layers;
        t.axis = self.axis;
        let n = self.noises[noise].len();
        self.layers += n * LAYER;
        self.axis += n * t.counts().iter().sum::<usize>() * 3;
        self.tables.push(t);
        t.layers
    }

    fn set(&mut self, s: &mut Scope, code: String) -> String {
        let n = self.name();
        writeln!(s.out, "  let {n} = {code};").unwrap();
        n
    }

    /// Values of another grid that covers this one, `cell` blocks a step.
    fn beside(&mut self, f: &F, s: &mut Scope, cell: [i32; 3], more: [i32; 3]) -> (usize, Grid) {
        let g = s.grid;
        let mut from = [0; 3];
        let mut size = [1; 3];
        let mut step = [1; 3];
        for a in 0..3 {
            if cell[a] == 0 {
                continue; // one value for all of this axis
            }
            from[a] = floor_to(g.from[a], cell[a]);
            let last = floor_to(g.from[a] + (g.size[a] - 1) * g.step[a], cell[a]);
            size[a] = (last - from[a]) / cell[a] + 1 + more[a];
            step[a] = cell[a];
        }
        let grid = Grid { from, step, size };
        let (at, level) = self.pass(f, grid);
        s.level = s.level.max(level + 1);
        (at, grid)
    }

    fn value(&mut self, f: &F, s: &mut Scope) -> String {
        let key = Rc::as_ptr(f);
        if let Some((_, v)) = s.known.iter().rev().find(|k| k.0 == key) {
            return v.clone();
        }
        let v = self.work_out(f, s);
        s.known.push((key, v.clone()));
        v
    }

    /// `f` in a branch of its own, whose value goes to `var`.
    fn branch(&mut self, f: &F, s: &mut Scope, var: &str) {
        let known = s.known.len();
        let v = self.value(f, s);
        writeln!(s.out, "  {var} = {v};").unwrap();
        s.known.truncate(known);
    }

    fn noise(&mut self, n: usize, xz: f64, y: f64, moved: Option<(usize, usize, usize)>, s: &mut Scope) -> String {
        self.noise_of(n, xz, y, moved, false, s)
    }

    /// Has a noise worked out for all points of the grid, and reads it. `moved`: where the
    /// values are that move its places, and the level from which they are there.
    fn noise_of(&mut self, n: usize, xz: f64, y: f64, moved: Option<(usize, usize, usize)>, turned: bool, s: &mut Scope) -> String {
        let g = s.grid;
        let key = (n, xz.to_bits(), y.to_bits(), moved.iter().flat_map(|m| [m.0, m.1]).chain([turned as usize]).collect::<Vec<_>>());
        let found = self.passes.iter().find(|p| p.grid == g && p.job.as_ref().is_some_and(|j| j.key == key)).map(|p| (p.at, p.level));
        let (at, level) = found.unwrap_or_else(|| {
            let first = self.tables(n, g, xz, y, turned, moved.is_some());
            let at = self.vals;
            self.vals += g.points();
            let (x, z, level) = moved.unwrap_or_default();
            let bits = xz.to_bits();
            let mut words = vec![first as u32, self.noises[n].len() as u32, at as u32, turned as u32, g.size[1] as u32, g.size[2] as u32, g.points() as u32];
            words.extend([x as u32, z as u32, g.from[0] as u32, g.step[0] as u32, g.from[2] as u32, g.step[2] as u32, (bits >> 32) as u32, bits as u32, 0]);
            assert_eq!(words.len(), JOB);
            self.passes.push(Pass { grid: g, at, code: String::new(), level, job: Some(Job { words, moved: moved.is_some(), key }) });
            (at, level)
        });
        s.level = s.level.max(level + 1);
        self.set(s, format!("vals[{at}u + {} + (i.z + i.x * {}u) * {}u]", s.iy, g.size[2], g.size[1]))
    }

    fn work_out(&mut self, f: &F, s: &mut Scope) -> String {
        let g = s.grid;
        match &**f {
            Node::Const(v) => lit(*v),
            Node::Cache(i) | Node::Same(i) => self.value(i, s),
            Node::Flat(i) => {
                if g.size[1] == 1 || !Self::dear(i) {
                    return self.value(i, s);
                }
                let grid = Grid { from: [g.from[0], 0, g.from[2]], step: [g.step[0], 1, g.step[2]], size: [g.size[0], 1, g.size[2]] };
                let (at, level) = self.pass(i, grid);
                s.level = s.level.max(level + 1);
                self.set(s, format!("vals[{at}u + i.z + i.x * {}u]", g.size[2]))
            }
            Node::Gradient(axis, from, min, max, value, factor) => {
                let c = match axis {
                    'X' => "bx",
                    'Y' => &s.by,
                    _ => "bz",
                };
                self.set(s, format!("{} + f32(clamp({c}, {min}, {max}) - ({from})) * {}", lit(*value), lit(*factor)))
            }
            Node::Noise(n, xz, y) => self.noise(*n, *xz, *y, None, s),
            Node::ShiftB(n) => self.noise_of(*n, 0.25, 0.25, None, true, s),
            Node::NoiseXz(x, z, n, xz, y) => {
                let ((x, lx), (z, lz)) = (self.pass(x, g), self.pass(z, g));
                self.noise(*n, *xz, *y, Some((x, z, lx.max(lz) + 1)), s)
            }
            Node::Map(i, code) => {
                let v = self.value(i, s);
                self.set(s, words(code, &[("v", &v)]))
            }
            Node::Two(l, r, code) => {
                let (a, b) = (self.value(l, s), self.value(r, s));
                self.set(s, words(code, &[("a", &a), ("b", &b)]))
            }
            Node::Lerp(a, x, y) => {
                let a = self.value(a, s);
                let var = self.name();
                writeln!(s.out, "  var {var}: f32;\n  if ({a} == 0.0) {{").unwrap();
                self.branch(x, s, &var);
                writeln!(s.out, "  }} else if ({a} == 1.0) {{").unwrap();
                self.branch(y, s, &var);
                writeln!(s.out, "  }} else {{").unwrap();
                let known = s.known.len();
                let (x, y) = (self.value(x, s), self.value(y, s));
                s.known.truncate(known);
                writeln!(s.out, "  {var} = mixf({a}, {x}, {y});\n  }}").unwrap();
                var
            }
            Node::RangeChoice(i, min, max, inside, outside) => {
                let v = self.value(i, s);
                let var = self.name();
                writeln!(s.out, "  var {var}: f32;\n  if ({v} >= {} && {v} < {}) {{", lit(*min), lit(*max)).unwrap();
                self.branch(inside, s, &var);
                writeln!(s.out, "  }} else {{").unwrap();
                self.branch(outside, s, &var);
                writeln!(s.out, "  }}").unwrap();
                var
            }
            Node::Select(i, limits, all) => {
                let v = self.value(i, s);
                let var = self.name();
                writeln!(s.out, "  var {var}: f32;").unwrap();
                for (k, f) in all.iter().enumerate() {
                    match limits.get(k) {
                        Some(t) => writeln!(s.out, "  {}if ({v} < {}) {{", if k > 0 { "} else " } else { "" }, lit(*t)).unwrap(),
                        None => writeln!(s.out, "  }} else {{").unwrap(),
                    }
                    self.branch(f, s, &var);
                }
                writeln!(s.out, "  }}").unwrap();
                var
            }
            Node::Spline(c, coords) => {
                let coords: Vec<String> = coords.iter().map(|c| self.value(c, s)).collect();
                let name = self.curve(c, coords.len());
                self.kept.push(f.clone());
                self.set(s, format!("{name}({})", coords.join(", ")))
            }
            Node::UpscaleNearest(i, cell) => {
                let fits = |a: usize| (g.size[a] == 1 || g.step[a] % cell[a] == 0) && g.from[a].rem_euclid(cell[a]) == 0;
                // (One value along Y for all, if it is flat.)
                let flat = matches!(**i, Node::Flat(_));
                if fits(0) && fits(2) && (flat || fits(1)) {
                    return self.value(i, s);
                }
                let c = if flat { [cell[0], 0, cell[2]] } else { *cell };
                let (at, b) = self.beside(i, s, c, [0; 3]);
                let ix = |a: usize, i: &str| format!("u32(({} + i32({i}) * {}) / {})", g.from[a] - b.from[a], g.step[a], b.step[a]);
                let iy = if flat { "0u".to_string() } else { ix(1, &s.iy) };
                self.set(s, format!("vals[{at}u + {iy} + ({} + {} * {}u) * {}u]", ix(2, "i.z"), ix(0, "i.x"), b.size[2], b.size[1]))
            }
            Node::Upscale(i, cell, modes) => {
                let fits = |a: usize| g.step[a] % cell[a] == 0 && g.from[a].rem_euclid(cell[a]) == 0;
                if (0..3).all(fits) {
                    return self.value(i, s);
                }
                assert!((0..3).all(|a| modes[a] == "Linear" || cell[a] == 1), "{modes:?} {cell:?}");
                assert!((0..3).all(|a| cell[a] % g.step[a] == 0 && (g.from[a] - floor_to(g.from[a], cell[a])) % g.step[a] == 0), "{g:?}");
                let more = std::array::from_fn(|a| (cell[a] > 1) as i32);
                let (at, b) = self.beside(i, s, *cell, more);
                let n = self.name();
                // Places and cells in steps of this grid.
                let place = |a: usize, i: &str| format!("u32({} + i32({i}))", (g.from[a] - b.from[a]) / g.step[a]);
                writeln!(s.out, "  let {n}p = vec3<u32>({}, {}, {});", place(0, "i.x"), place(1, &s.iy), place(2, "i.z")).unwrap();
                let call = if cell[1] > 1 { "between" } else { "between_flat" };
                let c: [i32; 3] = std::array::from_fn(|a| cell[a] / g.step[a]);
                writeln!(s.out, "  let {n} = {call}({at}u, vec2<u32>({}u, {}u), {n}p, vec3<u32>({}u, {}u, {}u));", b.size[1], b.size[2], c[0], c[1], c[2]).unwrap();
                n
            }
            Node::Top { density, upper, lower, cell } => {
                assert_eq!(g.size[1], 1);
                let upper = self.value(upper, s);
                let var = self.name();
                // Heights that may be looked at, as a grid of their own (for the tables).
                let highest = 320;
                let tall = Grid { from: [g.from[0], *lower, g.from[2]], step: [g.step[0], *cell, g.step[2]], size: [g.size[0], (highest - lower) / cell + 1, g.size[2]] };
                writeln!(s.out, "  var {var} = f32({lower});").unwrap();
                writeln!(s.out, "  for (var {var}y = i32(floor({upper} / f32({cell}))) * {cell}; {var}y > {lower}; {var}y = {var}y - {cell}) {{").unwrap();
                writeln!(s.out, "  let {var}i = u32({var}y - ({lower})) / {cell}u;").unwrap();
                let flat: Vec<_> = s.known.iter().filter(|_| false).cloned().collect();
                let mut inner = Scope { grid: tall, level: s.level, out: String::new(), known: flat, iy: format!("{var}i"), by: format!("{var}y") };
                let v = self.value(density, &mut inner);
                s.level = inner.level;
                s.out.push_str(&inner.out);
                writeln!(s.out, "  if ({v} > 0.0) {{ {var} = f32({var}y); break; }}\n  }}").unwrap();
                var
            }
        }
    }

    /// The highest place of each column of a grid (an index along Y, or -1) where `f` is over
    /// 0, looked for from the top down: where they are in `vals`.
    pub fn tops(&mut self, f: &F, grid: Grid) -> usize {
        let [x, y, z] = grid.size;
        let mut s = Scope { grid, level: 0, out: String::new(), known: Vec::new(), iy: "iy".into(), by: "by".into() };
        let v = self.value(f, &mut s);
        let at = self.vals;
        self.vals += (x * z) as usize;
        let code = format!(
            "  let bx = tile.x + ({}) + i32(i.x);\n  let bz = tile.y + ({}) + i32(i.z);\n  var top = -1.0;\n  for (var y = {}; y >= 0; y = y - 1) {{\n  let iy = u32(y);\n  let by = ({}) + y;\n{}  if ({v} > 0.0) {{ top = f32(y); break; }}\n  }}\n  vals[{at}u + i.z + i.x * {z}u] = top;\n",
            grid.from[0],
            grid.from[2],
            y - 1,
            grid.from[1],
            s.out
        );
        assert_eq!(grid.step, [1; 3]);
        self.passes.push(Pass { grid: Grid { size: [x, 1, z], ..grid }, at, code, level: s.level, job: None });
        at
    }

    /// Where the values at the corners of the noise's cells are: all that is needed to work
    /// out any block between them.
    pub fn corners(&self) -> std::ops::Range<usize> {
        let of = |p: &&Pass| p.job.is_none() && p.grid.step == [4, 8, 4];
        let from = self.passes.iter().filter(of).map(|p| p.at).min().unwrap();
        from..self.passes.iter().filter(of).map(|p| p.at + p.grid.points()).max().unwrap()
    }

    /// A function for a curve and those in it.
    fn curve(&mut self, c: &Rc<Curve>, coords: usize) -> String {
        if let Some(n) = self.curves.get(&Rc::as_ptr(c)) {
            return n.clone();
        }
        let n = self.curve_fn(c, coords);
        self.curves.insert(Rc::as_ptr(c), n.clone());
        n
    }

    fn curve_fn(&mut self, c: &Curve, coords: usize) -> String {
        let args = |t: &str| (0..coords).map(|i| format!("c{i}{t}")).collect::<Vec<_>>().join(", ");
        let Curve::Multi { coord, locs, values, ders } = c else { panic!("a curve of one value") };
        let subs: Vec<String> = values
            .iter()
            .map(|v| match v {
                Curve::Const(v) => lit(*v),
                multi => format!("{}({})", self.curve_fn(multi, coords), args("")),
            })
            .collect();
        let name = format!("curve{}", self.name());
        let last = locs.len() - 1;
        let end = |i: usize| if ders[i] == 0.0 { subs[i].clone() } else { format!("{} + {} * (x - {})", subs[i], lit(ders[i]), lit(locs[i])) };
        let mut b = format!("fn {name}({}) -> f32 {{\n  let x = c{coord};\n  if (x <= {}) {{ return {}; }}\n  if (x >= {}) {{ return {}; }}\n", args(": f32"), lit(locs[0]), end(0), lit(locs[last]), end(last));
        for i in 0..last {
            let dx = locs[i + 1] - locs[i];
            let body = format!("return curve_part((x - {}) / {}, {}, {}, {}, {});", lit(locs[i]), lit(dx), subs[i], subs[i + 1], lit(ders[i] * dx), lit(-ders[i + 1] * dx));
            if i + 1 < last {
                writeln!(b, "  if (x < {}) {{ {body} }}", lit(locs[i + 1])).unwrap();
            } else {
                writeln!(b, "  {body}\n}}").unwrap();
            }
        }
        self.functions.push_str(&b);
        name
    }

    /// The passes in the order they can run, noises on grids of one size as one step.
    pub fn steps(&self) -> Vec<Step> {
        let mut out: Vec<Step> = Vec::new();
        let mut order: Vec<usize> = (0..self.passes.len()).collect();
        order.sort_by_key(|i| self.passes[*i].level);
        for i in order {
            let p = &self.passes[i];
            let moved = p.job.as_ref().map(|j| j.moved);
            if moved.is_some() && let Some(s) = out.iter_mut().find(|s| s.level == p.level && s.moved == moved && self.passes[s.passes[0]].grid.points() == p.grid.points()) {
                s.passes.push(i);
                continue;
            }
            out.push(Step { level: p.level, moved, passes: vec![i] });
        }
        out
    }

    /// The whole WGSL, with one entry point (`step0`, `step1`...) for each step, and the jobs.
    pub fn wgsl(&self, steps: &[Step]) -> (String, Vec<u32>) {
        let second = 1.0181268882175227f64.to_bits();
        let mut w = include_str!("lib.wgsl").replace("SECOND_HI", &format!("{}u", second >> 32)).replace("SECOND_LO", &format!("{}u", second as u32));
        w.push_str(include_str!("made.wgsl"));
        w.push_str(&self.functions);
        let mut jobs = Vec::new();
        for (i, s) in steps.iter().enumerate() {
            if let Some(moved) = s.moved {
                let name = if moved { "place_job" } else { "noise_job" };
                writeln!(w, "@compute @workgroup_size(64, 1, 1)\nfn step{i}s(@builtin(global_invocation_id) i: vec3<u32>) {{ {name}({}u + i.y * {JOB}u, i.x); }}", jobs.len()).unwrap();
                jobs.extend(s.passes.iter().flat_map(|p| self.passes[*p].job.as_ref().unwrap().words.iter().copied()));
                continue;
            }
            let p = &self.passes[s.passes[0]];
            let [x, y, z] = p.grid.size;
            writeln!(w, "@compute @workgroup_size(4, 4, 4)\nfn step{i}s(@builtin(global_invocation_id) i: vec3<u32>) {{\n  if (any(i >= vec3<u32>({x}u, {y}u, {z}u))) {{ return; }}\n{}}}", p.code).unwrap();
        }
        (w, jobs)
    }

    /// How many workgroups a step needs.
    pub fn groups(&self, s: &Step) -> [u32; 3] {
        let g = self.passes[s.passes[0]].grid;
        if s.moved.is_some() { [(g.points() as u32).div_ceil(64), s.passes.len() as u32, 1] } else { g.size.map(|v| (v as u32).div_ceil(4)) }
    }
}

/// What the GPU is told to do at once: a formula, or some noises.
pub struct Step {
    level: usize,
    pub moved: Option<bool>,
    pub passes: Vec<usize>,
}

/// Replaces whole words.
fn words(code: &str, with: &[(&str, &str)]) -> String {
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        match with.iter().find(|w| w.0 == word) {
            Some(w) => out.push_str(w.1),
            None => out.push_str(word),
        }
        word.clear();
    };
    for c in code.chars() {
        if c.is_alphanumeric() || c == '_' || c == '.' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}
