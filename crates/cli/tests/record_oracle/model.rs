//! Chains over records, evaluated stage by stage: every stage over every
//! element before the next, as the language defines them. Deliberately
//! independent from the compiler and runtime: i128 arithmetic for
//! overflow, Neumaier summation in index order for floats.
use std::fmt::Write;

#[derive(Clone, Debug)]
pub struct Tx {
    pub id: i64,
    pub amount: i64,
    pub big: i64,
    pub ok: bool,
    pub rate: f64,
    pub name: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub enum Stage {
    /// `filter(t => t.ok)`
    Ok,
    /// `filter(t => not t.ok)`
    NotOk,
    /// `filter(t => t.id < n)`
    IdBelow(i64),
    /// `filter(t => t.name == s)`
    Named(&'static str),
    /// `map(t => t.amount)`
    Amount,
    /// `map(t => t.big)`
    Big,
    /// `map(t => t.rate / 2.0)`
    Rate,
    /// `map(t => t.name)`
    Name,
    /// `map(t => t.id & 7)`
    Bits,
    /// `map(t => t.amount * k)`: can overflow.
    Times(i64),
    /// `filter(x => x > n)` over ints.
    Above(i64),
    /// `filter(r => r > f)` over floats.
    FloatAbove(f64),
    /// `filter(s => s == x)` over strings.
    StrIs(&'static str),
}

#[derive(Clone, Copy, Debug)]
pub enum Terminal {
    Sum,
    Count,
    /// `reduce(seed, (m, x) => if x > m then x else m)`
    Max(i64),
    /// `reduce(seed, (acc, x) => acc + x)`
    Add(i64),
    /// `any(x => x > n)`
    Any(i64),
    /// `all(x => x > n)`
    All(i64),
    /// `find(t => t.id > n)`, printed as its id, or -1.
    FindId(i64),
}

#[derive(Clone, Debug)]
enum V {
    Rec(Tx),
    Int(i64),
    Float(f64),
    Str(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The runtime's message: `integer overflow: a op b`.
    pub message: String,
}

fn checked(a: i64, op: char, b: i64) -> Result<i64, Failure> {
    let wide = match op {
        '+' => i128::from(a) + i128::from(b),
        '*' => i128::from(a) * i128::from(b),
        _ => unreachable!(),
    };
    i64::try_from(wide).map_err(|_| Failure { message: format!("integer overflow: {a} {op} {b}") })
}

/// What a chain gives: a printed line, or a float to compare.
#[derive(Clone, Debug)]
pub enum Out {
    Line(String),
    Float(f64),
}

#[derive(Clone, Debug)]
pub struct Chain {
    pub stages: Vec<Stage>,
    pub terminal: Terminal,
}

impl Chain {
    pub fn eval(&self, input: &[Tx]) -> Result<Out, Failure> {
        let mut values: Vec<V> = input.iter().cloned().map(V::Rec).collect();
        for stage in &self.stages {
            let mut next = Vec::new();
            for v in values {
                match (stage, v) {
                    (Stage::Ok, V::Rec(t)) => if t.ok { next.push(V::Rec(t)) },
                    (Stage::NotOk, V::Rec(t)) => if !t.ok { next.push(V::Rec(t)) },
                    (Stage::IdBelow(n), V::Rec(t)) => if t.id < *n { next.push(V::Rec(t)) },
                    (Stage::Named(s), V::Rec(t)) => if t.name == *s { next.push(V::Rec(t)) },
                    (Stage::Amount, V::Rec(t)) => next.push(V::Int(t.amount)),
                    (Stage::Big, V::Rec(t)) => next.push(V::Int(t.big)),
                    (Stage::Rate, V::Rec(t)) => next.push(V::Float(t.rate / 2.0)),
                    (Stage::Name, V::Rec(t)) => next.push(V::Str(t.name)),
                    (Stage::Bits, V::Rec(t)) => next.push(V::Int(t.id & 7)),
                    (Stage::Times(k), V::Rec(t)) => next.push(V::Int(checked(t.amount, '*', *k)?)),
                    (Stage::Above(n), V::Int(x)) => if x > *n { next.push(V::Int(x)) },
                    (Stage::FloatAbove(f), V::Float(r)) => if r > *f { next.push(V::Float(r)) },
                    (Stage::StrIs(s), V::Str(x)) => if x == *s { next.push(V::Str(x)) },
                    (stage, v) => panic!("ill-typed chain: {stage:?} over {v:?}"),
                }
            }
            values = next;
        }
        let int = |v: &V| match v { V::Int(x) => *x, v => panic!("not an int: {v:?}") };
        Ok(match self.terminal {
            Terminal::Sum if self.floats() => {
                let (mut s, mut c) = (0.0f64, 0.0f64);
                for v in &values {
                    let V::Float(x) = v else { unreachable!() };
                    let t = s + x;
                    c += if s.abs() >= x.abs() { (s - t) + x } else { (x - t) + s };
                    s = t;
                }
                Out::Float(s + c)
            }
            Terminal::Sum | Terminal::Add(_) => {
                let mut acc = if let Terminal::Add(seed) = self.terminal { seed } else { 0 };
                for v in &values {
                    acc = checked(acc, '+', int(v))?;
                }
                Out::Line(acc.to_string())
            }
            Terminal::Count => Out::Line(values.len().to_string()),
            Terminal::Max(seed) => Out::Line(values.iter().map(int).fold(seed, |m, x| if x > m { x } else { m }).to_string()),
            Terminal::Any(n) => Out::Line(values.iter().map(int).any(|x| x > n).to_string()),
            Terminal::All(n) => Out::Line(values.iter().map(int).all(|x| x > n).to_string()),
            Terminal::FindId(n) => Out::Line(values.iter().find_map(|v| match v {
                V::Rec(t) if t.id > n => Some(t.id),
                _ => None,
            }).unwrap_or(-1).to_string()),
        })
    }

    /// Whether the elements reaching the terminal are floats: the last map
    /// is the one to floats.
    fn floats(&self) -> bool {
        let maps = |s: &&Stage| matches!(s, Stage::Amount | Stage::Big | Stage::Rate | Stage::Name | Stage::Bits | Stage::Times(_));
        self.stages.iter().rev().find(maps).is_some_and(|s| matches!(s, Stage::Rate))
    }

    /// `print(…)` of the chain over `name`; a float result is compared
    /// with the expected value, printing `true`.
    pub fn source(&self, name: &str, expected: Option<f64>) -> String {
        let mut code = format!("    print({}", if matches!(self.terminal, Terminal::FindId(_)) { "(" } else { "" });
        code.push_str(name);
        for stage in &self.stages {
            let s = match stage {
                Stage::Ok => "filter(t => t.ok)".to_string(),
                Stage::NotOk => "filter(t => not t.ok)".into(),
                Stage::IdBelow(n) => format!("filter(t => t.id < {})", literal(*n)),
                Stage::Named(s) => format!("filter(t => t.name == \"{s}\")"),
                Stage::Amount => "map(t => t.amount)".into(),
                Stage::Big => "map(t => t.big)".into(),
                Stage::Rate => "map(t => t.rate / 2.0)".into(),
                Stage::Name => "map(t => t.name)".into(),
                Stage::Bits => "map(t => t.id & 7)".into(),
                Stage::Times(k) => format!("map(t => t.amount * {})", literal(*k)),
                Stage::Above(n) => format!("filter(x => x > {})", literal(*n)),
                Stage::FloatAbove(f) => format!("filter(r => r > {f:?})"),
                Stage::StrIs(s) => format!("filter(s => s == \"{s}\")"),
            };
            let _ = write!(code, ".{s}");
        }
        let t = match self.terminal {
            Terminal::Sum => "sum()".to_string(),
            Terminal::Count => "count()".into(),
            Terminal::Max(seed) => format!("reduce({}, (m, x) => if x > m then x else m)", literal(seed)),
            Terminal::Add(seed) => format!("reduce({}, (acc, x) => acc + x)", literal(seed)),
            Terminal::Any(n) => format!("any(x => x > {})", literal(n)),
            Terminal::All(n) => format!("all(x => x > {})", literal(n)),
            Terminal::FindId(n) => format!("find(t => t.id > {}) catch {}).id", literal(n), record(&MISSING)),
        };
        let _ = write!(code, ".{t}");
        if let Some(f) = expected {
            let _ = write!(code, " == {f:?}");
        }
        code.push_str(")\n");
        code
    }
}

const MISSING: Tx = Tx { id: -1, amount: 0, big: 0, ok: false, rate: 0.0, name: "" };

/// Spell MIN without requiring the parser to accept its positive magnitude.
pub fn literal(n: i64) -> String {
    if n == i64::MIN { "(-9223372036854775807 - 1)".into() } else { n.to_string() }
}

pub fn record(t: &Tx) -> String {
    format!("Tx(id: {}, amount: {}, big: {}, ok: {}, rate: {:?}, name: \"{}\")",
        literal(t.id), literal(t.amount), literal(t.big), t.ok, t.rate, t.name)
}

pub const DECLARATION: &str = "type Tx(id: int, amount: int, big: int, ok: bool, rate: float, name: str)\n";

/// `name: [Tx] = [...]`
pub fn binding(name: &str, input: &[Tx]) -> String {
    let items: Vec<String> = input.iter().map(record).collect();
    format!("    {name}: [Tx] = [{}]\n", items.join(", "))
}
