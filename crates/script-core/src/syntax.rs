//! Parse only approved source. No interpreter output ever reaches this module.
use std::collections::BTreeMap;

pub(crate) enum Arg {
    Text(String),
    Block(Vec<Command>, bool),
}
pub(crate) struct Command {
    pub name: String,
    pub named: BTreeMap<String, Arg>,
    pub rest: Option<Arg>,
    pub reset: bool,
}

type Result<T> = std::result::Result<T, &'static str>;

fn literal(input: &mut &str, named: bool) -> Result<String> {
    let quote = input.starts_with('"');
    if quote {
        *input = &input[1..];
    }
    let mut out = String::new();
    let mut chars = input.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if quote && c == '"' {
            *input = &input[i + 1..];
            return Ok(out);
        }
        if !quote && (c == '|' || named && c.is_whitespace() || input[i..].starts_with(":}")) {
            *input = &input[i..];
            return Ok(out.trim_end().into());
        }
        if c == '\\'
            && chars
                .peek()
                .is_some_and(|(_, n)| quote || "|{}\"\\:".contains(*n))
        {
            if let Some((_, next)) = chars.next() {
                out.push(next);
            }
        } else {
            out.push(c);
        }
    }
    if quote {
        return Err("unclosed_quote");
    }
    *input = "";
    Ok(out.trim_end().into())
}

fn arg(input: &mut &str, depth: u8, named: bool) -> Result<Arg> {
    if let Some(after) = input.strip_prefix("{:") {
        *input = after;
        let body = parse(input, depth + 1)?;
        let immediate = input.starts_with("()");
        if immediate {
            *input = &input[2..];
        }
        Ok(Arg::Block(body, immediate))
    } else {
        literal(input, named).map(Arg::Text)
    }
}

pub(crate) fn parse(input: &mut &str, depth: u8) -> Result<Vec<Command>> {
    if depth > 16 {
        return Err("closure_depth");
    }
    let mut commands = Vec::new();
    let mut reset = false;
    loop {
        *input = input.trim_start();
        if input.is_empty() {
            return if depth == 0 {
                Ok(commands)
            } else {
                Err("unclosed_closure")
            };
        }
        if let Some(tail) = input.strip_prefix(":}") {
            if depth == 0 {
                return Err("unexpected_close");
            }
            *input = tail;
            return Ok(commands);
        }
        if let Some(tail) = input.strip_prefix("||") {
            reset = true;
            *input = tail;
            continue;
        }
        if let Some(tail) = input.strip_prefix('|') {
            *input = tail;
            continue;
        }
        if input.starts_with("//") || input.starts_with("/#") {
            *input = &input[input.find(['\n', '|']).unwrap_or(input.len())..];
            continue;
        }
        if let Some(rest) = input.strip_prefix("/*") {
            *input = rest.split_once("*/").ok_or("comment")?.1;
            continue;
        }
        let tail = input.strip_prefix('/').ok_or("expected_command")?;
        let n = tail
            .find(|c: char| c.is_whitespace() || c == '|' || c == ':')
            .unwrap_or(tail.len());
        if n == 0 || !tail[..n].bytes().all(|b| b.is_ascii_alphabetic()) {
            return Err("invalid_command");
        }
        let mut cmd = Command {
            name: tail[..n].to_ascii_lowercase(),
            named: BTreeMap::new(),
            rest: None,
            reset,
        };
        reset = false;
        *input = &tail[n..];
        loop {
            *input = input.trim_start();
            if input.is_empty() || input.starts_with('|') || input.starts_with(":}") {
                break;
            }
            let n = input
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                .count();
            if n > 0 && input[n..].starts_with('=') {
                let key = input[..n].to_owned();
                *input = &input[n + 1..];
                cmd.named.insert(key, arg(input, depth, true)?);
            } else if cmd.rest.is_none() {
                cmd.rest = Some(arg(input, depth, false)?);
            } else {
                return Err("unexpected_argument");
            }
        }
        commands.push(cmd);
    }
}
