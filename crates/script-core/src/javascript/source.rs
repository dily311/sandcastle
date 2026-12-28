//! Reject native work that cannot be interrupted, and check concatenations
//! even inside synchronous callbacks (which don't yield to the async VM).
use super::Result;
use boa_engine::{
    ast::{
        expression::{
            literal::{Literal, LiteralKind},
            operator::{
                assign::AssignOp,
                binary::{ArithmeticOp, BinaryOp},
            },
            Expression, ImportCall, RegExpLiteral,
        },
        scope::Scope,
        visitor::{VisitWith, Visitor},
        Position, Spanned,
    },
    interner::Interner,
    parser::Parser,
    Source,
};
use std::{collections::BTreeMap, ops::ControlFlow};

pub(super) const CHECK: &str = "__storyCheck";

#[derive(Default)]
struct Guards(BTreeMap<Position, String>);

impl Guards {
    // Boa spans for calls start at the argument list and computed member
    // spans exclude the closing bracket. Only wrap complete primary values.
    fn check_operand(&mut self, expr: &Expression) {
        if matches!(
            expr,
            Expression::Identifier(_)
                | Expression::Parenthesized(_)
                | Expression::TemplateLiteral(_)
        ) {
            let span = expr.span();
            let prefix = self.0.entry(span.start()).or_default();
            prefix.push_str(CHECK);
            prefix.push('(');
            self.0.entry(span.end()).or_default().push(')');
        }
    }
}

impl<'a> Visitor<'a> for Guards {
    type BreakTy = ();
    fn visit_reg_exp_literal(&mut self, _: &'a RegExpLiteral) -> ControlFlow<()> {
        ControlFlow::Break(())
    }
    fn visit_import_call(&mut self, _: &'a ImportCall) -> ControlFlow<()> {
        ControlFlow::Break(())
    }
    fn visit_literal(&mut self, literal: &'a Literal) -> ControlFlow<()> {
        if matches!(literal.kind(), LiteralKind::BigInt(_)) {
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    }

    fn visit_expression(&mut self, expr: &'a Expression) -> ControlFlow<()> {
        match expr {
            Expression::Binary(op) if op.op() == BinaryOp::Arithmetic(ArithmeticOp::Add) => {
                self.check_operand(op.lhs());
                self.check_operand(op.rhs());
            }
            Expression::Assign(op) if op.op() == AssignOp::Add => self.check_operand(op.rhs()),
            Expression::TemplateLiteral(_) => self.check_operand(expr),
            _ => {}
        }
        expr.visit_with(self)
    }
}

pub(super) fn prepare(code: &str) -> Result<String> {
    // RuntimeLimits begin at bytecode execution. Bound pathological nesting
    // before entering the recursive parser, including deeply chained operators.
    let (mut depth, mut chain) = (0usize, 0);
    for b in code.bytes() {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b';' => chain = 0,
            b'!' | b'~' | b'.' | b'+' | b'-' | b'?' | b'=' | b'*' | b'&' | b'|' => chain += 1,
            _ => {}
        }
        if depth > 48 || chain > 256 {
            return Err("js_complexity");
        }
    }
    let mut interner = Interner::default();
    let ast = Parser::new(Source::from_bytes(code))
        .parse_script(&Scope::new_global(), &mut interner)
        .map_err(|_| "js_syntax")?;
    let mut guards = Guards::default();
    if interner.get(CHECK).is_some() || guards.visit_script(&ast).is_break() {
        return Err("js_unsupported");
    }
    // Preserve the original source and literal escaping. Boa positions count
    // Unicode code points, with CRLF treated as one line terminator.
    let mut output = String::with_capacity(code.len());
    let (mut line, mut col, mut cr) = (1, 1, false);
    for ch in code.chars() {
        if ch != '\n' || !cr {
            if let Some(insert) = guards.0.remove(&Position::new(line, col)) {
                output.push_str(&insert);
            }
            if matches!(ch, '\r' | '\n' | '\u{2028}' | '\u{2029}') {
                line += 1;
                col = 1;
            } else {
                col += 1;
            }
        }
        cr = ch == '\r';
        output.push(ch);
    }
    if !guards.0.is_empty() {
        return Err("js_syntax");
    }
    Ok(output)
}
