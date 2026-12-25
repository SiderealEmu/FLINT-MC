//! As much of Molang, the language of Bedrock's animations, as the expressions of Flint's use:
//! so that tests can do what a client does with them.

use std::collections::HashMap;

/// What an expression can ask of the entity it is for.
#[derive(Clone, Debug, Default)]
pub struct Actor {
    pub vars: HashMap<String, f64>,
    /// What the server told it, by number and by name.
    pub properties: HashMap<String, f64>,
    /// Seconds it has been there, and the way to the viewer (up and down, round).
    pub life: f64,
    pub eye: [f64; 2],
}

impl Actor {
    /// Run some statements.
    pub fn run(&mut self, text: &str) {
        let mut m = Molang { s: text.as_bytes(), at: 0, on: true, of: self };
        m.block();
        assert_eq!(m.at, text.len(), "{:?} is left over", &text[m.at..]);
    }

    /// What an expression comes to. A variable that nothing has set is a mistake.
    pub fn value(&mut self, text: &str) -> f64 {
        let mut m = Molang { s: text.as_bytes(), at: 0, on: true, of: self };
        let v = m.value();
        assert_eq!(m.at, text.len(), "{:?} is left over", &text[m.at..]);
        v.unwrap_or_else(|| panic!("{text:?} has no value"))
    }
}

struct Molang<'a> {
    s: &'a [u8],
    at: usize,
    /// This part counts; one of a choice not taken is only passed over.
    on: bool,
    of: &'a mut Actor,
}

type Value = Option<f64>;

impl Molang<'_> {
    fn sees(&self, t: &str) -> bool {
        self.s[self.at..].starts_with(t.as_bytes())
    }

    fn eat(&mut self, t: &str) -> bool {
        let yes = self.sees(t);
        self.at += if yes { t.len() } else { 0 };
        yes
    }

    fn need(&mut self, t: &str) {
        assert!(self.eat(t), "{t:?} missing at {:?}", String::from_utf8_lossy(&self.s[self.at..]));
    }

    fn word(&mut self) -> String {
        let from = self.at;
        while self.s.get(self.at).is_some_and(|c| c.is_ascii_alphanumeric() || b"._".contains(c)) {
            self.at += 1;
        }
        String::from_utf8_lossy(&self.s[from..self.at]).into_owned()
    }

    /// Statements up to the end, or to the end of a block.
    fn block(&mut self) {
        while self.at < self.s.len() && !self.sees("}") {
            let from = self.at;
            let name = self.word();
            if !name.is_empty() && self.sees("=") && !self.sees("==") {
                self.at += 1;
                let v = self.value().unwrap_or(0.0);
                if self.on {
                    assert!(v.is_finite(), "{name} is {v}");
                    self.of.vars.insert(name, v);
                }
            } else {
                self.at = from;
                self.value();
            }
            self.need(";");
        }
    }

    /// `None` is a variable nothing has set.
    fn value(&mut self) -> Value {
        let v = self.or();
        if !self.eat("?") {
            return v;
        }
        let yes = v.unwrap_or(0.0) != 0.0;
        let a = self.choice(yes);
        let b = if self.eat(":") { self.choice(!yes) } else { None };
        if yes { a } else { b }
    }

    fn choice(&mut self, taken: bool) -> Value {
        let on = self.on;
        self.on &= taken;
        let v = if self.eat("{") {
            self.block();
            self.need("}");
            None
        } else {
            self.value()
        };
        self.on = on;
        v
    }

    /// Operators of one rank, from left to right.
    fn row(&mut self, next: fn(&mut Self) -> Value, ways: &[(&str, fn(f64, f64) -> f64)]) -> Value {
        let mut v = next(self);
        while let Some((_, f)) = ways.iter().find(|w| self.eat(w.0)) {
            v = Some(f(v.unwrap_or(0.0), next(self).unwrap_or(0.0)));
        }
        v
    }

    fn or(&mut self) -> Value {
        self.row(Self::and, &[("||", |a, b| (a != 0.0 || b != 0.0) as u8 as f64)])
    }

    fn and(&mut self) -> Value {
        self.row(Self::same, &[("&&", |a, b| (a != 0.0 && b != 0.0) as u8 as f64)])
    }

    fn same(&mut self) -> Value {
        self.row(Self::order, &[("==", |a, b| (a == b) as u8 as f64), ("!=", |a, b| (a != b) as u8 as f64)])
    }

    fn order(&mut self) -> Value {
        let ways: [(&str, fn(f64, f64) -> f64); 4] = [
            ("<=", |a, b| (a <= b) as u8 as f64),
            (">=", |a, b| (a >= b) as u8 as f64),
            ("<", |a, b| (a < b) as u8 as f64),
            (">", |a, b| (a > b) as u8 as f64),
        ];
        self.row(Self::or_else, &ways)
    }

    fn or_else(&mut self) -> Value {
        let mut v = self.sum();
        while self.eat("??") {
            v = v.or(self.sum());
        }
        v
    }

    fn sum(&mut self) -> Value {
        self.row(Self::product, &[("+", |a, b| a + b), ("-", |a, b| a - b)])
    }

    fn product(&mut self) -> Value {
        self.row(Self::atom, &[("*", |a, b| a * b), ("/", |a, b| a / b)])
    }

    fn atom(&mut self) -> Value {
        if self.eat("-") {
            return Some(-self.atom().unwrap_or(0.0));
        }
        if self.eat("(") {
            let v = self.value();
            self.need(")");
            return v;
        }
        let w = self.word();
        if let Ok(n) = w.parse::<f64>() {
            return Some(n);
        }
        if w == "q.life_time" {
            return Some(self.of.life);
        }
        // Numbers of the actor, by the name of their query, and the time since the last frame.
        if ["q.variant", "q.mark_variant", "q.skin_id", "q.delta_time"].contains(&w.as_str()) {
            return Some(*self.of.properties.get(&w).unwrap_or(&0.0));
        }
        if w == "q.property" {
            self.need("('");
            let end = self.s[self.at..].iter().position(|c| *c == b'\'').expect("the end of a property's name");
            let name = String::from_utf8_lossy(&self.s[self.at..self.at + end]).into_owned();
            self.at += end;
            self.need("')");
            return Some(*self.of.properties.get(&name).unwrap_or_else(|| panic!("no property {name:?}")));
        }
        if !w.starts_with("math.") && w != "q.rotation_to_camera" {
            assert!(w.starts_with("v."), "{w:?} at {:?}", String::from_utf8_lossy(&self.s[self.at..]));
            return self.of.vars.get(&w).copied();
        }
        self.need("(");
        let mut a = vec![self.value().unwrap_or(0.0)];
        while self.eat(",") {
            a.push(self.value().unwrap_or(0.0));
        }
        self.need(")");
        if !self.on {
            return None;
        }
        Some(match w.as_str() {
            "math.cos" => a[0].to_radians().cos(),
            "math.sin" => a[0].to_radians().sin(),
            "math.acos" => a[0].acos().to_degrees(),
            "math.atan2" => a[0].atan2(a[1]).to_degrees(),
            "math.sqrt" => a[0].sqrt(),
            "math.min" => a[0].min(a[1]),
            "math.mod" => a[0] % a[1],
            "math.floor" => a[0].floor(),
            "math.clamp" => a[0].max(a[1]).min(a[2]),
            "math.lerp" => a[0] + (a[1] - a[0]) * a[2],
            "math.lerprotate" => a[0] + ((a[1] - a[0] + 180.0).rem_euclid(360.0) - 180.0) * a[2],
            "q.rotation_to_camera" => self.of.eye[a[0] as usize],
            f => panic!("{f}"),
        })
    }
}
