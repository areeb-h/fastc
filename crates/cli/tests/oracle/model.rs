//! Deliberately independent from the compiler and runtime.
use std::fmt::{self, Display};

#[derive(Clone, Copy, Debug)]
pub enum Op { Add, Sub, Mul, Mod }

impl Display for Op {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self { Self::Add => "+", Self::Sub => "-", Self::Mul => "*", Self::Mod => "%" })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    pub stage: usize,
    pub op: String,
}

fn arithmetic(op: Op, lhs: i64, rhs: i64, stage: usize) -> Result<i64, Failure> {
    let a = i128::from(lhs);
    let b = i128::from(rhs);
    let wide = match op {
        Op::Add => a + b,
        Op::Sub => a - b,
        Op::Mul => a * b,
        // The generated subset uses positive literal divisors exclusively.
        Op::Mod => {
            assert!(b > 0);
            let r = a % b;
            if r < 0 { r + b } else { r }
        }
    };
    i64::try_from(wide).map_err(|_| Failure {
        stage, op: format!("{lhs} {op} {rhs}"),
    })
}

#[derive(Clone, Debug)]
pub enum Expr {
    Input,
    Literal(i64),
    Binary(Op, Box<Expr>, Box<Expr>),
}

pub fn binary(op: Op, a: Expr, b: Expr) -> Expr {
    Expr::Binary(op, Box::new(a), Box::new(b))
}

impl Expr {
    fn eval(&self, input: i64, stage: usize) -> Result<i64, Failure> {
        match self {
            Self::Input => Ok(input),
            Self::Literal(n) => Ok(*n),
            Self::Binary(op, a, b) => {
                let lhs = a.eval(input, stage)?;
                let rhs = b.eval(input, stage)?;
                arithmetic(*op, lhs, rhs, stage)
            }
        }
    }

    pub fn source(&self) -> String {
        match self {
            Self::Input => "it".into(),
            Self::Literal(n) => literal(*n),
            Self::Binary(op, a, b) => format!("({} {op} {})", a.source(), b.source()),
        }
    }
}

// Spell MIN without requiring the parser to accept its positive magnitude.
pub fn literal(n: i64) -> String {
    if n == i64::MIN { "(-9223372036854775807 - 1)".into() }
    else { n.to_string() }
}

#[derive(Clone, Debug)]
pub enum Stage {
    Filter(i64, i64),
    Map(Expr),
}

#[derive(Clone, Debug)]
pub struct Case {
    pub values: Vec<i64>,
    pub stages: Vec<Stage>,
    pub seed: i64,
}

impl Case {
    pub fn eval(&self) -> Result<i64, Failure> {
        let mut values = self.values.clone();
        for (stage, action) in self.stages.iter().enumerate() {
            values = match action {
                Stage::Filter(lo, hi) => values.into_iter().filter(|v| lo <= v && v <= hi).collect(),
                Stage::Map(expr) => values.into_iter()
                    .map(|v| expr.eval(v, stage)).collect::<Result<_, _>>()?,
            };
        }
        let mut acc = self.seed;
        for v in values {
            acc = arithmetic(Op::Add, acc, v, self.stages.len())?;
        }
        Ok(acc)
    }

    pub fn source(&self, name: &str) -> String {
        let mut code = format!("    mut {name}: [int] = []\n");
        for v in &self.values {
            code.push_str(&format!("    {name}.push({})\n", literal(*v)));
        }
        code.push_str(&format!("    print({name}"));
        for stage in &self.stages {
            match stage {
                Stage::Filter(lo, hi) => code.push_str(&format!(
                    ".filter(it >= {} and it <= {})", literal(*lo), literal(*hi))),
                Stage::Map(expr) => code.push_str(&format!(".map({})", expr.source())),
            }
        }
        code.push_str(&format!(".reduce({}, (acc, x) => acc + x))\n", literal(self.seed)));
        code
    }
}
