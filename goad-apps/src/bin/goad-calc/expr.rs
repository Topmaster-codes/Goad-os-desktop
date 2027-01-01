// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading and working out what is typed into the calculator. An expression is
//! parsed once into a tree, so that the graph can evaluate it at every pixel.

use std::collections::HashMap;
use std::f64::consts::{E, PI, TAU};

/// long enough for anything typed, short enough that the tree stays shallow
pub const MAX_LENGTH: usize = 500;
const MAX_DEPTH: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Angle {
    Deg,
    Rad,
    Grad,
}

impl Angle {
    // how many of this unit make a whole turn
    fn turn(self) -> f64 {
        match self {
            Self::Deg => 360.0,
            Self::Rad => TAU,
            Self::Grad => 400.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
}

#[derive(Debug)]
pub enum Expr {
    Number(f64),
    Name(String),
    Neg(Box<Expr>),
    Factorial(Box<Expr>),
    Percent(Box<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
    Call(Function, Vec<Expr>),
}

macro_rules! functions {
    ($($variant:ident $name:literal),* $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Debug)]
        pub enum Function { $($variant),* }

        impl Function {
            fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$variant),)*
                    _ => None,
                }
            }

            fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name),*
                }
            }
        }
    };
}

functions!(
    Sin "sin", Cos "cos", Tan "tan", Asin "asin", Acos "acos", Atan "atan",
    Sinh "sinh", Cosh "cosh", Tanh "tanh", Asinh "asinh", Acosh "acosh", Atanh "atanh",
    Sqrt "sqrt", Cbrt "cbrt", Abs "abs", Sign "sign", Exp "exp",
    Ln "ln", Log "log", Log2 "log2",
    Floor "floor", Ceil "ceil", Round "round",
    Min "min", Max "max", Gcd "gcd", Lcm "lcm", Ncr "ncr", Npr "npr",
);

/// What names mean while an expression is worked out.
pub struct Env<'a> {
    pub angle: Angle,
    pub variables: &'a HashMap<String, f64>,
    pub answer: f64,
    /// set only while drawing a graph
    pub x: Option<f64>,
}

/// whether a name is taken, so a variable cannot be given it
pub fn is_reserved(name: &str) -> bool {
    matches!(name, "pi" | "π" | "tau" | "τ" | "e" | "ans" | "x" | "mod")
        || Function::from_name(&name.to_ascii_lowercase()).is_some()
}

#[derive(Clone, PartialEq, Debug)]
enum Token {
    Number(f64),
    Name(String),
    Symbol(char),
}

fn tokens(source: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = source.chars().collect();
    let digit = |at: usize| chars.get(at).is_some_and(char::is_ascii_digit);
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        if c.is_whitespace() {
            at += 1;
        } else if c.is_ascii_digit() || c == '.' {
            let start = at;
            while digit(at) || chars.get(at) == Some(&'.') {
                at += 1;
            }
            // 1.5e-3 is one number; a lone e after a number is the constant
            if matches!(chars.get(at), Some('e' | 'E')) {
                if digit(at + 1) {
                    at += 1;
                } else if matches!(chars.get(at + 1), Some('+' | '-')) && digit(at + 2) {
                    at += 2;
                }
                while digit(at) {
                    at += 1;
                }
            }
            let text: String = chars[start..at].iter().collect();
            let value = text
                .parse()
                .map_err(|_| format!("\"{text}\" is not a number"))?;
            tokens.push(Token::Number(value));
        } else if matches!(c, 'π' | 'τ') {
            tokens.push(Token::Name(c.to_string()));
            at += 1;
        } else if c.is_alphabetic() || c == '_' {
            let start = at;
            while chars
                .get(at)
                .is_some_and(|&c| (c.is_alphanumeric() && !matches!(c, 'π' | 'τ')) || c == '_')
            {
                at += 1;
            }
            tokens.push(Token::Name(chars[start..at].iter().collect()));
        } else {
            let symbol = match c {
                '*' if chars.get(at + 1) == Some(&'*') => {
                    at += 1;
                    '^'
                }
                '×' | '·' => '*',
                '÷' => '/',
                '−' => '-',
                '+' | '-' | '*' | '/' | '^' | '!' | '%' | '(' | ')' | ',' | '√' | '²' | '³' => {
                    c
                }
                _ => return Err(format!("\"{c}\" is not something I can work out")),
            };
            tokens.push(Token::Symbol(symbol));
            at += 1;
        }
    }
    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn eat(&mut self, symbol: char) -> bool {
        let found = self.peek() == Some(&Token::Symbol(symbol));
        if found {
            self.at += 1;
        }
        found
    }

    // every way of nesting goes through here, which bounds the recursion
    fn deeper(&mut self) -> Result<(), String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("Too deeply nested".into());
        }
        Ok(())
    }

    fn sum(&mut self) -> Result<Expr, String> {
        let mut left = self.product()?;
        loop {
            let op = if self.eat('+') {
                Op::Add
            } else if self.eat('-') {
                Op::Sub
            } else {
                return Ok(left);
            };
            left = Expr::Binary(op, Box::new(left), Box::new(self.product()?));
        }
    }

    fn product(&mut self) -> Result<Expr, String> {
        let mut left = self.signed()?;
        loop {
            let op = if self.eat('*') {
                Op::Mul
            } else if self.eat('/') {
                Op::Div
            } else if matches!(self.peek(), Some(Token::Name(name)) if name == "mod") {
                self.at += 1;
                Op::Mod
            } else if self.starts_factor() {
                // 2π, 3(4 + 1), 2 sin(x)
                Op::Mul
            } else {
                return Ok(left);
            };
            left = Expr::Binary(op, Box::new(left), Box::new(self.signed()?));
        }
    }

    // whether what comes next can be multiplied without a sign; a number cannot,
    // so that "2 3" is a mistake and not 6
    fn starts_factor(&self) -> bool {
        matches!(self.peek(), Some(Token::Name(_) | Token::Symbol('(' | '√')))
    }

    // a minus binds looser than a power: -2^2 is -4
    fn signed(&mut self) -> Result<Expr, String> {
        self.deeper()?;
        let expr = if self.eat('-') {
            Expr::Neg(Box::new(self.signed()?))
        } else if self.eat('+') {
            self.signed()?
        } else {
            self.power()?
        };
        self.depth -= 1;
        Ok(expr)
    }

    // powers group to the right: 2^3^2 is 2^9
    fn power(&mut self) -> Result<Expr, String> {
        let base = self.postfix()?;
        if self.eat('^') {
            let exponent = self.signed()?;
            return Ok(Expr::Binary(Op::Pow, Box::new(base), Box::new(exponent)));
        }
        Ok(base)
    }

    fn postfix(&mut self) -> Result<Expr, String> {
        let mut expr = self.primary()?;
        // a long run of these would nest as deep as brackets do
        let mut run = 0;
        loop {
            expr = if self.eat('!') {
                Expr::Factorial(Box::new(expr))
            } else if self.eat('%') {
                Expr::Percent(Box::new(expr))
            } else if self.eat('²') {
                Expr::Binary(Op::Pow, Box::new(expr), Box::new(Expr::Number(2.0)))
            } else if self.eat('³') {
                Expr::Binary(Op::Pow, Box::new(expr), Box::new(Expr::Number(3.0)))
            } else {
                return Ok(expr);
            };
            run += 1;
            if run > MAX_DEPTH {
                return Err("Too deeply nested".into());
            }
        }
    }

    fn primary(&mut self) -> Result<Expr, String> {
        let Some(token) = self.peek().cloned() else {
            return Err("The expression is not finished".into());
        };
        self.at += 1;
        match token {
            Token::Number(value) => Ok(Expr::Number(value)),
            Token::Symbol('(') => {
                let inside = self.sum()?;
                self.close()?;
                Ok(inside)
            }
            Token::Symbol('√') => {
                self.deeper()?;
                let inside = self.power()?;
                self.depth -= 1;
                Ok(Expr::Call(Function::Sqrt, vec![inside]))
            }
            Token::Name(name) => match Function::from_name(&name.to_ascii_lowercase()) {
                Some(function) => self.call(function),
                None => Ok(Expr::Name(name)),
            },
            Token::Symbol(symbol) => Err(format!("Something is missing before \"{symbol}\"")),
        }
    }

    // brackets still open at the very end are closed for you
    fn close(&mut self) -> Result<(), String> {
        if self.eat(')') || self.peek().is_none() {
            Ok(())
        } else {
            Err("A bracket is not closed".into())
        }
    }

    fn call(&mut self, function: Function) -> Result<Expr, String> {
        let name = function.name();
        if !self.eat('(') {
            return Err(format!("{name} needs brackets, as in {name}(2)"));
        }
        let mut arguments = vec![self.sum()?];
        while self.eat(',') {
            arguments.push(self.sum()?);
        }
        self.close()?;

        let count = arguments.len();
        let fits = match function {
            Function::Log => count <= 2,
            Function::Ncr | Function::Npr => count == 2,
            Function::Min | Function::Max | Function::Gcd | Function::Lcm => true,
            _ => count == 1,
        };
        if !fits {
            return Err(format!("{name} does not take {count} values"));
        }
        Ok(Expr::Call(function, arguments))
    }
}

pub fn parse(source: &str) -> Result<Expr, String> {
    if source.chars().count() > MAX_LENGTH {
        return Err("The expression is too long".into());
    }
    let mut parser = Parser {
        tokens: tokens(source)?,
        at: 0,
        depth: 0,
    };
    let expr = parser.sum()?;
    match parser.peek() {
        None => Ok(expr),
        Some(Token::Symbol(')')) => Err("There is one \")\" too many".into()),
        Some(_) => Err("A sign is missing between two numbers".into()),
    }
}

pub fn evaluate(expr: &Expr, env: &Env) -> Result<f64, String> {
    let value = match expr {
        Expr::Number(value) => *value,
        Expr::Name(name) => match name.as_str() {
            "pi" | "π" => PI,
            "tau" | "τ" => TAU,
            "e" => E,
            "ans" => env.answer,
            "x" => env.x.ok_or("x is only used on the graph")?,
            _ => *env
                .variables
                .get(name)
                .ok_or_else(|| format!("I don't know \"{name}\""))?,
        },
        Expr::Neg(inside) => -evaluate(inside, env)?,
        Expr::Factorial(inside) => factorial(evaluate(inside, env)?)?,
        Expr::Percent(inside) => evaluate(inside, env)? / 100.0,
        Expr::Binary(op, left, right) => binary(*op, evaluate(left, env)?, evaluate(right, env)?)?,
        Expr::Call(function, arguments) => {
            let values = arguments
                .iter()
                .map(|argument| evaluate(argument, env))
                .collect::<Result<Vec<_>, _>>()?;
            call(*function, &values, env.angle)?
        }
    };
    if value.is_nan() {
        Err("Undefined for real numbers".into())
    } else if value.is_infinite() {
        Err("Too large".into())
    } else {
        Ok(value)
    }
}

// what is left after two numbers cancel is rounding, so 0.1 + 0.2 - 0.3 is 0
fn settle(sum: f64, a: f64, b: f64) -> f64 {
    if sum.abs() <= a.abs().max(b.abs()) * 4.0 * f64::EPSILON {
        0.0
    } else {
        sum
    }
}

fn binary(op: Op, a: f64, b: f64) -> Result<f64, String> {
    Ok(match op {
        Op::Add => settle(a + b, a, b),
        Op::Sub => settle(a - b, a, b),
        Op::Mul => a * b,
        Op::Div if b == 0.0 => return Err("Cannot divide by zero".into()),
        Op::Div => a / b,
        Op::Mod if b == 0.0 => return Err("Cannot divide by zero".into()),
        // the remainder takes the sign of the divisor, as in mathematics
        Op::Mod => a - b * (a / b).floor(),
        Op::Pow if a == 0.0 && b < 0.0 => return Err("Cannot divide by zero".into()),
        Op::Pow => a.powf(b),
    })
}

fn whole(value: f64) -> Result<f64, String> {
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 {
        Ok(value)
    } else {
        Err("This needs a whole number".into())
    }
}

fn factorial(n: f64) -> Result<f64, String> {
    let n = whole(n)?;
    if n < 0.0 {
        return Err("This needs a number that is not negative".into());
    }
    if n > 170.0 {
        return Err("Too large".into());
    }
    Ok((2..=n as u32).map(f64::from).product())
}

// ordered choices (nPr), or unordered ones (nCr)
fn choose(n: f64, r: f64, ordered: bool) -> Result<f64, String> {
    let (n, r) = (whole(n)?, whole(r)?);
    if n < 0.0 || r < 0.0 || r > n {
        return Err("This needs 0 ≤ r ≤ n".into());
    }
    let steps = if ordered { r } else { r.min(n - r) };
    let mut result = 1.0;
    let mut step = 0.0;
    while step < steps {
        result *= n - step;
        if !ordered {
            result /= step + 1.0;
        }
        if result.is_infinite() {
            return Err("Too large".into());
        }
        step += 1.0;
        // every factor of an ordered choice is at least 1, so a huge r overflows first
        if step > 100_000.0 {
            return Err("Too large".into());
        }
    }
    Ok(if ordered { result } else { result.round() })
}

fn gcd(a: f64, b: f64) -> f64 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0.0 {
        (a, b) = (b, a % b);
    }
    a
}

// sine and cosine that are exact at every quarter turn, where rounding would
// otherwise leave sin(180°) a hair away from nothing
fn sin_cos(value: f64, angle: Angle) -> (f64, f64) {
    let quarters = value / angle.turn() * 4.0;
    if (quarters - quarters.round()).abs() < 1e-12 * quarters.abs().max(1.0) {
        return match quarters.round().rem_euclid(4.0) as u8 {
            0 => (0.0, 1.0),
            1 => (1.0, 0.0),
            2 => (0.0, -1.0),
            _ => (-1.0, 0.0),
        };
    }
    (value / angle.turn() * TAU).sin_cos()
}

fn call(function: Function, values: &[f64], angle: Angle) -> Result<f64, String> {
    use Function::*;
    let x = values[0];
    let from_radians = |radians: f64| radians / TAU * angle.turn();
    Ok(match function {
        Sin => sin_cos(x, angle).0,
        Cos => sin_cos(x, angle).1,
        Tan => match sin_cos(x, angle) {
            (_, 0.0) => return Err("tan is undefined here".into()),
            (sin, cos) => sin / cos,
        },
        Asin => from_radians(x.asin()),
        Acos => from_radians(x.acos()),
        Atan => from_radians(x.atan()),
        Sinh => x.sinh(),
        Cosh => x.cosh(),
        Tanh => x.tanh(),
        Asinh => x.asinh(),
        Acosh => x.acosh(),
        Atanh => x.atanh(),
        Sqrt => x.sqrt(),
        Cbrt => x.cbrt(),
        Abs => x.abs(),
        Sign if x == 0.0 => 0.0,
        Sign => x.signum(),
        Exp => x.exp(),
        Ln | Log | Log2 if x <= 0.0 => return Err("Logarithms need a positive number".into()),
        Ln => x.ln(),
        Log => match values.get(1) {
            Some(&base) if base <= 0.0 || base == 1.0 => {
                return Err("That base has no logarithm".into());
            }
            Some(&base) => x.ln() / base.ln(),
            None => x.log10(),
        },
        Log2 => x.log2(),
        Floor => x.floor(),
        Ceil => x.ceil(),
        Round => x.round(),
        Min => values.iter().copied().fold(x, f64::min),
        Max => values.iter().copied().fold(x, f64::max),
        Gcd => {
            let mut result = 0.0;
            for &value in values {
                result = gcd(result, whole(value)?);
            }
            result
        }
        Lcm => {
            let mut result: f64 = 1.0;
            for &value in values {
                let value = whole(value)?.abs();
                if value == 0.0 {
                    return Ok(0.0);
                }
                result = result / gcd(result, value) * value;
                whole(result).map_err(|_| "Too large")?;
            }
            result
        }
        Ncr => choose(x, values[1], false)?,
        Npr => choose(x, values[1], true)?,
    })
}

/// A number as the calculator shows it, to twelve significant digits so that
/// binary rounding does not show. Whole numbers that are exact appear in full.
pub fn format(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return format!("{value:.0}");
    }
    let scientific = format!("{value:.11e}");
    let (digits, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let trim = |text: &str| {
        if text.contains('.') {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            text.to_owned()
        }
    };
    if !(-7..15).contains(&exponent) {
        return format!("{}e{exponent}", trim(digits));
    }
    let decimals = (11 - exponent).max(0) as usize;
    trim(&format!("{value:.decimals$}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(source: &str, angle: Angle) -> Result<String, String> {
        let variables = HashMap::from([("a".to_owned(), 4.0)]);
        let env = Env {
            angle,
            variables: &variables,
            answer: 10.0,
            x: None,
        };
        Ok(format(evaluate(&parse(source)?, &env)?))
    }

    #[track_caller]
    fn check(source: &str, expected: &str) {
        assert_eq!(run(source, Angle::Deg).as_deref(), Ok(expected), "{source}");
    }

    #[track_caller]
    fn fails(source: &str) {
        assert!(run(source, Angle::Deg).is_err(), "{source}");
    }

    #[test]
    fn order_of_operations() {
        check("2+3*4", "14");
        check("(2+3)*4", "20");
        check("2^3^2", "512");
        check("-2^2", "-4");
        check("(-2)^2", "4");
        check("2^-1", "0.5");
        check("10-4-3", "3");
        check("100/5/2", "10");
        check("7 mod 3", "1");
        check("-7 mod 3", "2");
        check("2**10", "1024");
        check("6 × 7 ÷ 2 − 1", "20");
    }

    #[test]
    fn multiplying_without_a_sign() {
        check("2(3+4)", "14");
        check("(1+1)(2+2)", "8");
        check("2a", "8");
        check("2ans+1", "21");
        check("2π", "6.28318530718");
        check("2pi", "6.28318530718");
        check("3sqrt(4)", "6");
        check("2e", "5.43656365692");
        fails("2 3");
    }

    #[test]
    fn numbers_and_postfixes() {
        check("1.5e3", "1500");
        check("2E-3", "0.002");
        check(".5+.25", "0.75");
        check("5!", "120");
        check("0!", "1");
        check("3!^2", "36");
        check("50%", "0.5");
        check("200*10%", "20");
        check("3²+4²", "25");
        check("√16+1", "5");
        check("√(9)", "3");
        fails("1.2.3");
        fails("(-1)!");
        fails("2.5!");
        fails("171!");
    }

    #[test]
    fn functions() {
        check("sin(30)", "0.5");
        check("sin(180)", "0");
        check("cos(90)", "0");
        check("tan(45)", "1");
        check("asin(1)", "90");
        check("atan(1)", "45");
        check("sqrt(2)^2", "2");
        check("cbrt(-8)", "-2");
        check("ln(e^3)", "3");
        check("log(1000)", "3");
        check("log(8, 2)", "3");
        check("exp(0)", "1");
        check("min(3, 1, 2)", "1");
        check("max(3, 1, 2)", "3");
        check("gcd(12, 18)", "6");
        check("lcm(4, 6)", "12");
        check("ncr(52, 5)", "2598960");
        check("nPr(5, 2)", "20");
        check("SIN(30)", "0.5");
        fails("tan(90)");
        fails("sqrt(-1)");
        fails("ln(0)");
        fails("asin(2)");
        fails("ncr(2, 5)");
        fails("sin 30");
        fails("sin(1, 2)");
        fails("ncr(1e15, 5e14)");
    }

    #[test]
    fn angle_units() {
        assert_eq!(run("sin(π/2)", Angle::Rad).as_deref(), Ok("1"));
        assert_eq!(run("sin(π)", Angle::Rad).as_deref(), Ok("0"));
        assert_eq!(run("cos(200)", Angle::Grad).as_deref(), Ok("-1"));
        assert!(run("tan(π/2)", Angle::Rad).is_err());
    }

    #[test]
    fn rounding_does_not_show() {
        check("0.1+0.2", "0.3");
        check("0.1+0.2-0.3", "0");
        check("1/3", "0.333333333333");
        check("2^53", "9.00719925474e15");
        check("999999999999999", "999999999999999");
        check("20!", "2.43290200818e18");
        check("1/10^9", "1e-9");
        check("0.000001", "0.000001");
        check("-1234.5", "-1234.5");
    }

    #[test]
    fn brackets_and_mistakes() {
        // unfinished brackets are closed, extra ones are not ignored
        check("2*(3+4", "14");
        check("sqrt(16", "4");
        fails("2+3)");
        fails("");
        fails("2+");
        fails("()");
        fails("1/0");
        fails("0^-1");
        fails("10^400");
        fails("banana");
        fails("x+1");
        fails("2 $ 3");
    }

    #[test]
    fn deep_nesting_is_refused_without_crashing() {
        assert!(parse(&"(".repeat(400)).is_err());
        assert!(parse(&format!("{}1", "-".repeat(400))).is_err());
        assert!(parse(&format!("1{}", "!".repeat(400))).is_err());
        assert!(parse(&"√".repeat(400)).is_err());
        assert!(parse(&"2^".repeat(200)).is_err());
        assert!(parse(&"1+".repeat(1000)).is_err());
    }

    #[test]
    fn reserved_names() {
        assert!(is_reserved("x"));
        assert!(is_reserved("Sin"));
        assert!(is_reserved("ans"));
        assert!(!is_reserved("radius"));
    }
}
