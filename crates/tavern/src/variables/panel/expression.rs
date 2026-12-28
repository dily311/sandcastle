use super::{MAX_EXPR_DEPTH, MAX_EXPR_TOKENS};
use crate::variables::{as_number, text, VariableState};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Token<'a> {
    Atom(&'a str),
    Quoted(&'a str),
    Key(&'a str),
    Open,
    Close,
    Not,
    And,
    Or,
    Compare(&'a str),
}
use Token::*;

fn boundary(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '(' | ')' | '!' | '=' | '<' | '>' | '&' | '|' | '"' | '\''
        )
}

fn word(s: &str) -> Token<'_> {
    match s {
        "and" => And,
        "or" => Or,
        "not" => Not,
        "contains" => Compare(s),
        _ => Atom(s),
    }
}

fn quoted(s: &str) -> Option<(&str, &str)> {
    let quote = s.chars().next()?;
    let mut escaped = false;
    for (i, c) in s.char_indices().skip(1) {
        if !escaped && c == quote {
            return Some((&s[1..i], &s[i + 1..]));
        }
        escaped = !escaped && c == '\\';
    }
    None
}
fn unescape(s: &str) -> String {
    let mut chars = s.chars();
    let mut result = String::new();
    while let Some(c) = chars.next() {
        result.push(if c == '\\' {
            chars.next().unwrap_or(c)
        } else {
            c
        });
    }
    result
}

pub(super) fn quoted_key(key: &str) -> Option<String> {
    if !key.starts_with(['"', '\'']) {
        return None;
    }
    let (value, tail) = quoted(key)?;
    tail.is_empty().then(|| unescape(value))
}

fn lex(mut s: &str) -> Option<Vec<Token<'_>>> {
    let mut tokens = vec![];
    loop {
        s = s.trim_start();
        if s.is_empty() {
            return Some(tokens);
        }
        if tokens.len() == MAX_EXPR_TOKENS {
            return None;
        }
        if let Some(op) = ["==", "!=", ">=", "<=", "&&", "||", ">", "<", "!", "(", ")"]
            .into_iter()
            .find(|op| s.starts_with(op))
        {
            tokens.push(match op {
                "&&" => And,
                "||" => Or,
                "!" => Not,
                "(" => Open,
                ")" => Close,
                _ => Compare(op),
            });
            s = &s[op.len()..];
            continue;
        }
        let getter = s.strip_prefix("getvar::");
        if let Some(key) = getter {
            s = key.trim_start();
        }
        if s.starts_with(['"', '\'']) {
            let (v, tail) = quoted(s)?;
            tokens.push(if getter.is_some() { Key(v) } else { Quoted(v) });
            s = tail;
            continue;
        }
        let mut end = s.find(boundary).unwrap_or(s.len());
        if end == 0 {
            return None;
        }
        if getter.is_some() {
            // Legacy keys can contain spaces up to the next operator.
            loop {
                let tail = s[end..].trim_start();
                let n = tail.find(boundary).unwrap_or(tail.len());
                if n == 0 || !matches!(word(&tail[..n]), Atom(_)) {
                    break;
                }
                end = s.len() - tail.len() + n;
            }
            tokens.push(Key(&s[..end]));
        } else {
            tokens.push(word(&s[..end]));
        }
        s = &s[end..];
    }
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::String(s) => {
            !s.trim().is_empty() && s.trim() != "0" && !s.trim().eq_ignore_ascii_case("false")
        }
        Value::Number(n) => n.as_f64() != Some(0.0),
        _ => false,
    }
}

fn compare(a: &Value, op: &str, b: &Value) -> bool {
    if a.is_null() || b.is_null() {
        return false;
    }
    if op == "contains" {
        let needle = text(b);
        return !needle.is_empty() && text(a).contains(&needle);
    }
    let numbers = as_number(a).zip(as_number(b));
    if matches!(op, "==" | "!=") {
        let same = if a.is_number() || b.is_number() {
            numbers.is_some_and(|(a, b)| a == b)
        } else if a.is_boolean() || b.is_boolean() {
            text(a).eq_ignore_ascii_case(&text(b))
        } else {
            a == b
        };
        return same == (op == "==");
    }
    numbers.is_some_and(|(a, b)| match op {
        "<" => a < b,
        "<=" => a <= b,
        ">" => a > b,
        ">=" => a >= b,
        _ => false,
    })
}

struct Parser<'a> {
    tokens: std::iter::Peekable<std::vec::IntoIter<Token<'a>>>,
    state: &'a VariableState,
}
impl Parser<'_> {
    // Even short-circuited operands must parse. Only evaluated atoms read state.
    fn expression(&mut self, depth: usize, eval: bool) -> Option<Value> {
        let mut lhs = self.conjunction(depth, eval)?;
        while self.tokens.next_if_eq(&Or).is_some() {
            let rhs = self.conjunction(depth, eval && !truthy(&lhs))?;
            lhs = (truthy(&lhs) || truthy(&rhs)).into();
        }
        Some(lhs)
    }
    fn conjunction(&mut self, depth: usize, eval: bool) -> Option<Value> {
        let mut lhs = self.comparison(depth, eval)?;
        while self.tokens.next_if_eq(&And).is_some() {
            let rhs = self.comparison(depth, eval && truthy(&lhs))?;
            lhs = (truthy(&lhs) && truthy(&rhs)).into();
        }
        Some(lhs)
    }
    fn comparison(&mut self, mut depth: usize, eval: bool) -> Option<Value> {
        let mut negate = 0;
        while self.tokens.next_if_eq(&Not).is_some() {
            depth += 1;
            negate += 1;
        }
        let mut value = self.atom(depth, eval)?;
        if let Some(Compare(op)) = self.tokens.next_if(|t| matches!(t, Compare(_))) {
            let rhs = self.atom(depth, eval)?;
            value = (eval && compare(&value, op, &rhs)).into();
        }
        if negate > 0 {
            value = (truthy(&value) ^ (negate % 2 == 1)).into();
        }
        Some(value)
    }
    fn atom(&mut self, depth: usize, eval: bool) -> Option<Value> {
        if depth > MAX_EXPR_DEPTH {
            return None;
        }
        match self.tokens.next()? {
            Open => {
                let v = self.expression(depth + 1, eval)?;
                self.tokens.next_if_eq(&Close)?;
                Some(v)
            }
            Quoted(_) | Key(_) | Atom(_) if !eval => Some(Value::Null),
            Quoted(s) => Some(Value::String(unescape(s))),
            Key(s) => Some(self.state.get(&unescape(s)).unwrap_or_default()),
            Atom("true") => Some(true.into()),
            Atom("false") => Some(false.into()),
            Atom(s) => match s.parse::<f64>() {
                Ok(n) if n.is_finite() => Some(n.into()),
                Ok(_) => None,
                Err(_) => Some(self.state.get(s).unwrap_or_default()),
            },
            _ => None,
        }
    }
}

pub(super) fn evaluate(expr: &str, state: &VariableState, eval: bool) -> Option<bool> {
    let mut parser = Parser {
        tokens: lex(expr)?.into_iter().peekable(),
        state,
    };
    let value = parser.expression(0, eval)?;
    parser.tokens.next().is_none().then(|| truthy(&value))
}
