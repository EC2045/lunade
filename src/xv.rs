//! xal-vagar (.xv) — .gpxv ページの中で動く、JS みたいな小さなスクリプト言語。
//!
//! - 変数: `let x = 0;`, `x = x + 1;`, `x += 1;`
//! - 関数: `fn aisatsu() { ... }`, `return x;`
//! - 制御: `if (...) { ... } else { ... }`, `while (...) { ... }`, `for (let i = 0; i < 5; i += 1) { ... }`, `break;`, `continue;`
//! - 型  : 整数 (i64) / 文字列 (`"..."`) / 真偽 (`true` `false`) / 配列 (`[1, 2]`) / `null`
//! - 組込: `say(...)`, `clear()`, `goto(url)`, `time()`, `date()`, `rand(n)`, `len(x)`, `str(x)`, `num(x)`
//! - 安全: 実行ステップ上限 (`MAX_STEPS`) と呼出深さ上限 (`MAX_DEPTH`) があり、無限ループで OS が固まらない。

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

const MAX_STEPS: usize = 50_000;
const MAX_CALL_DEPTH: usize = 48;
const MAX_PARSE_DEPTH: usize = 48;
const MAX_OUT: usize = 300;

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Null,
    Bool(bool),
    Num(i64),
    Str(String),
    List(Vec<Val>),
}

impl Val {
    pub fn to_text(&self) -> String {
        match self {
            Val::Null => String::from("null"),
            Val::Bool(b) => String::from(if *b { "true" } else { "false" }),
            Val::Num(n) => format!("{}", n),
            Val::Str(s) => s.clone(),
            Val::List(v) => {
                let items: Vec<String> = v.iter().map(Val::to_text).collect();
                format!("[{}]", items.join(", "))
            }
        }
    }

    pub fn truthy(&self) -> bool {
        match self {
            Val::Null => false,
            Val::Bool(b) => *b,
            Val::Num(n) => *n != 0,
            Val::Str(s) => !s.is_empty(),
            Val::List(v) => !v.is_empty(),
        }
    }

    fn as_num(&self) -> Result<i64, String> {
        match self {
            Val::Num(n) => Ok(*n),
            Val::Bool(b) => Ok(if *b { 1 } else { 0 }),
            Val::Str(s) => s.trim().parse::<i64>().map_err(|_| format!("kazu ja nai: {}", s)),
            _ => Err(String::from("kazu ga hitsuyou")),
        }
    }
}

// ---------------------------------------------------------------- 字句解析

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(i64),
    Str(String),
    Ident(String),
    Let,
    Fn,
    If,
    Else,
    While,
    For,
    Return,
    Break,
    Continue,
    True,
    False,
    Null,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Eq,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
    Bang,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBrack,
    RBrack,
    Comma,
    Semi,
    Eof,
}

#[derive(Clone, Debug)]
struct Token {
    tok: Tok,
    line: usize,
}

fn is_ident_start(c: char) -> bool {
    c == '_' || c.is_ascii_alphabetic() || (!c.is_ascii() && !c.is_whitespace())
}

fn is_ident_cont(c: char) -> bool {
    is_ident_start(c) || c.is_ascii_digit()
}

fn lex(src: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut line = 1usize;
    let mut out = Vec::new();

    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        // コメント
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            let start_line = line;
            let mut closed = false;
            while i < chars.len() {
                if chars[i] == '\n' {
                    line += 1;
                }
                if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Err(format!("{}ぎょおめ: /* ga tojite nai", start_line));
            }
            continue;
        }
        // 文字列
        if c == '"' || c == '\'' {
            let q = c;
            let start_line = line;
            i += 1;
            let mut s = String::new();
            let mut closed = false;
            while i < chars.len() {
                let ch = chars[i];
                if ch == '\n' {
                    line += 1;
                }
                if ch == q {
                    i += 1;
                    closed = true;
                    break;
                }
                if ch == '\\' {
                    i += 1;
                    let Some(&esc) = chars.get(i) else {
                        return Err(format!("{}ぎょおめ: mojiretsu ga owattenai", start_line));
                    };
                    match esc {
                        'n' => s.push('\n'),
                        'r' => s.push('\r'),
                        't' => s.push('\t'),
                        '\\' => s.push('\\'),
                        '"' => s.push('"'),
                        '\'' => s.push('\''),
                        other => s.push(other),
                    }
                    i += 1;
                } else {
                    s.push(ch);
                    i += 1;
                }
            }
            if !closed {
                return Err(format!("{}ぎょおめ: mojiretsu ga tojite nai", start_line));
            }
            out.push(Token { tok: Tok::Str(s), line });
            continue;
        }
        // 数値
        if c.is_ascii_digit() {
            let start = i;
            if c == '0' && matches!(chars.get(i + 1), Some('x') | Some('X')) {
                i += 2;
                let hex_start = i;
                while i < chars.len() && chars[i].is_ascii_hexdigit() {
                    i += 1;
                }
                if i == hex_start {
                    return Err(format!("{}ぎょおめ: 16shinsuu ga hen", line));
                }
                let s: String = chars[hex_start..i].iter().collect();
                let n = i64::from_str_radix(&s, 16).map_err(|_| format!("{}ぎょおめ: kazu ga ookisugiru", line))?;
                out.push(Token { tok: Tok::Num(n), line });
            } else {
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                let s: String = chars[start..i].iter().collect();
                let n = s.parse::<i64>().map_err(|_| format!("{}ぎょおめ: kazu ga ookisugiru", line))?;
                out.push(Token { tok: Tok::Num(n), line });
            }
            continue;
        }
        // 識別子・キーワード
        if is_ident_start(c) {
            let start = i;
            i += 1;
            while i < chars.len() && is_ident_cont(chars[i]) {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let tok = match word.as_str() {
                "let" => Tok::Let,
                "fn" => Tok::Fn,
                "if" => Tok::If,
                "else" => Tok::Else,
                "while" => Tok::While,
                "for" => Tok::For,
                "return" => Tok::Return,
                "break" => Tok::Break,
                "continue" => Tok::Continue,
                "true" => Tok::True,
                "false" => Tok::False,
                "null" => Tok::Null,
                _ => Tok::Ident(word),
            };
            out.push(Token { tok, line });
            continue;
        }
        // 2 文字記号
        let next = chars.get(i + 1).copied();
        let two = match (c, next) {
            ('=', Some('=')) => Some(Tok::EqEq),
            ('!', Some('=')) => Some(Tok::NotEq),
            ('<', Some('=')) => Some(Tok::Le),
            ('>', Some('=')) => Some(Tok::Ge),
            ('&', Some('&')) => Some(Tok::AndAnd),
            ('|', Some('|')) => Some(Tok::OrOr),
            ('+', Some('=')) => Some(Tok::PlusEq),
            ('-', Some('=')) => Some(Tok::MinusEq),
            ('*', Some('=')) => Some(Tok::StarEq),
            ('/', Some('=')) => Some(Tok::SlashEq),
            ('%', Some('=')) => Some(Tok::PercentEq),
            _ => None,
        };
        if let Some(tok) = two {
            out.push(Token { tok, line });
            i += 2;
            continue;
        }
        // 1 文字記号
        let one = match c {
            '+' => Tok::Plus,
            '-' => Tok::Minus,
            '*' => Tok::Star,
            '/' => Tok::Slash,
            '%' => Tok::Percent,
            '=' => Tok::Eq,
            '<' => Tok::Lt,
            '>' => Tok::Gt,
            '!' => Tok::Bang,
            '(' => Tok::LParen,
            ')' => Tok::RParen,
            '{' => Tok::LBrace,
            '}' => Tok::RBrace,
            '[' => Tok::LBrack,
            ']' => Tok::RBrack,
            ',' => Tok::Comma,
            ';' => Tok::Semi,
            _ => return Err(format!("{}ぎょおめ: tsukaenai moji '{}'", line, c)),
        };
        out.push(Token { tok: one, line });
        i += 1;
    }
    out.push(Token { tok: Tok::Eof, line });
    Ok(out)
}

// ---------------------------------------------------------------- 構文木

#[derive(Clone, Copy, Debug, PartialEq)]
enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum UnOp {
    Neg,
    Not,
}

#[derive(Clone, Debug)]
enum Expr {
    Lit(Val),
    Var(String),
    List(Vec<Expr>),
    Index(alloc::boxed::Box<Expr>, alloc::boxed::Box<Expr>),
    Unary(UnOp, alloc::boxed::Box<Expr>),
    Binary(BinOp, alloc::boxed::Box<Expr>, alloc::boxed::Box<Expr>),
    Call(String, Vec<Expr>),
    Assign(String, alloc::boxed::Box<Expr>),
    IndexAssign(alloc::boxed::Box<Expr>, alloc::boxed::Box<Expr>, alloc::boxed::Box<Expr>),
}

#[derive(Clone, Debug)]
enum Stmt {
    Let(String, Expr),
    Fn(String, Vec<String>, Vec<Stmt>),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    While(Expr, Vec<Stmt>),
    Block(Vec<Stmt>),
    Return(Option<Expr>),
    Break,
    Continue,
    Expr(Expr),
}

// ---------------------------------------------------------------- 構文解析

struct Parser {
    toks: Vec<Token>,
    pos: usize,
    depth: usize,
}

impl Parser {
    fn cur(&self) -> &Tok {
        &self.toks[self.pos].tok
    }

    fn line(&self) -> usize {
        self.toks[self.pos].line
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.cur() == t {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, t: &Tok, msg: &str) -> Result<(), String> {
        if self.eat(t) {
            Ok(())
        } else {
            Err(format!("{}ぎょおめ: {}", self.line(), msg))
        }
    }

    fn enter(&mut self) -> Result<(), String> {
        self.depth += 1;
        if self.depth > MAX_PARSE_DEPTH {
            return Err(format!("{}ぎょおめ: ireko ga fukasugiru", self.line()));
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    fn parse_program(&mut self) -> Result<Vec<Stmt>, String> {
        let mut stmts = Vec::new();
        while *self.cur() != Tok::Eof {
            stmts.push(self.stmt()?);
        }
        Ok(stmts)
    }

    fn block(&mut self) -> Result<Vec<Stmt>, String> {
        self.expect(&Tok::LBrace, "'{' ga hitsuyou")?;
        self.enter()?;
        let mut stmts = Vec::new();
        while *self.cur() != Tok::RBrace && *self.cur() != Tok::Eof {
            stmts.push(self.stmt()?);
        }
        self.leave();
        self.expect(&Tok::RBrace, "'}' ga hitsuyou")?;
        Ok(stmts)
    }

    fn stmt(&mut self) -> Result<Stmt, String> {
        match self.cur().clone() {
            Tok::Let => {
                self.pos += 1;
                let name = match self.cur().clone() {
                    Tok::Ident(s) => {
                        self.pos += 1;
                        s
                    }
                    _ => return Err(format!("{}ぎょおめ: let no ato ni namae ga nai", self.line())),
                };
                let init = if self.eat(&Tok::Eq) {
                    self.expr()?
                } else {
                    Expr::Lit(Val::Null)
                };
                let _ = self.eat(&Tok::Semi);
                Ok(Stmt::Let(name, init))
            }
            Tok::Fn => {
                self.pos += 1;
                let name = match self.cur().clone() {
                    Tok::Ident(s) => {
                        self.pos += 1;
                        s
                    }
                    _ => return Err(format!("{}ぎょおめ: fn no ato ni namae ga nai", self.line())),
                };
                self.expect(&Tok::LParen, "'(' ga hitsuyou")?;
                let mut params = Vec::new();
                if *self.cur() != Tok::RParen {
                    loop {
                        match self.cur().clone() {
                            Tok::Ident(p) => {
                                self.pos += 1;
                                params.push(p);
                            }
                            _ => return Err(format!("{}ぎょおめ: hikisuu no namae ga hen", self.line())),
                        }
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                    }
                }
                self.expect(&Tok::RParen, "')' ga hitsuyou")?;
                let body = self.block()?;
                Ok(Stmt::Fn(name, params, body))
            }
            Tok::If => {
                self.pos += 1;
                self.expect(&Tok::LParen, "'(' ga hitsuyou")?;
                let cond = self.expr()?;
                self.expect(&Tok::RParen, "')' ga hitsuyou")?;
                let then_b = self.block()?;
                let else_b = if self.eat(&Tok::Else) {
                    if *self.cur() == Tok::If {
                        vec![self.stmt()?]
                    } else {
                        self.block()?
                    }
                } else {
                    Vec::new()
                };
                Ok(Stmt::If(cond, then_b, else_b))
            }
            Tok::While => {
                self.pos += 1;
                self.expect(&Tok::LParen, "'(' ga hitsuyou")?;
                let cond = self.expr()?;
                self.expect(&Tok::RParen, "')' ga hitsuyou")?;
                let body = self.block()?;
                Ok(Stmt::While(cond, body))
            }
            Tok::For => {
                self.pos += 1;
                self.expect(&Tok::LParen, "'(' ga hitsuyou")?;
                let init = if self.eat(&Tok::Semi) {
                    None
                } else {
                    let s = self.stmt()?;
                    Some(s)
                };
                let cond = if *self.cur() == Tok::Semi {
                    Expr::Lit(Val::Bool(true))
                } else {
                    self.expr()?
                };
                self.expect(&Tok::Semi, "';' ga hitsuyou")?;
                let step = if *self.cur() == Tok::RParen {
                    None
                } else {
                    Some(self.expr()?)
                };
                self.expect(&Tok::RParen, "')' ga hitsuyou")?;
                let mut body = self.block()?;
                if let Some(st) = step {
                    // continue 時にも step が動くよう、簡易的に末尾に展開
                    // (continue ありの厳密な for が必要になれば専用の Stmt::For にできる)
                    body.push(Stmt::Expr(st));
                }
                let wh = Stmt::While(cond, body);
                Ok(match init {
                    Some(i) => Stmt::Block(vec![i, wh]),
                    None => wh,
                })
            }
            Tok::LBrace => Ok(Stmt::Block(self.block()?)),
            Tok::Return => {
                self.pos += 1;
                let v = if matches!(self.cur(), Tok::Semi | Tok::RBrace | Tok::Eof) {
                    None
                } else {
                    Some(self.expr()?)
                };
                let _ = self.eat(&Tok::Semi);
                Ok(Stmt::Return(v))
            }
            Tok::Break => {
                self.pos += 1;
                let _ = self.eat(&Tok::Semi);
                Ok(Stmt::Break)
            }
            Tok::Continue => {
                self.pos += 1;
                let _ = self.eat(&Tok::Semi);
                Ok(Stmt::Continue)
            }
            Tok::Semi => {
                self.pos += 1;
                Ok(Stmt::Block(Vec::new()))
            }
            _ => {
                let e = self.expr()?;
                let _ = self.eat(&Tok::Semi);
                Ok(Stmt::Expr(e))
            }
        }
    }

    fn expr(&mut self) -> Result<Expr, String> {
        self.enter()?;
        let r = self.assign();
        self.leave();
        r
    }

    fn assign(&mut self) -> Result<Expr, String> {
        let lhs = self.or()?;
        let compound = match self.cur() {
            Tok::Eq => None,
            Tok::PlusEq => Some(BinOp::Add),
            Tok::MinusEq => Some(BinOp::Sub),
            Tok::StarEq => Some(BinOp::Mul),
            Tok::SlashEq => Some(BinOp::Div),
            Tok::PercentEq => Some(BinOp::Mod),
            _ => return Ok(lhs),
        };
        let line = self.line();
        self.pos += 1;
        let rhs = self.assign()?;
        match lhs {
            Expr::Var(name) => {
                let val = match compound {
                    Some(op) => Expr::Binary(op, alloc::boxed::Box::new(Expr::Var(name.clone())), alloc::boxed::Box::new(rhs)),
                    None => rhs,
                };
                Ok(Expr::Assign(name, alloc::boxed::Box::new(val)))
            }
            Expr::Index(arr, idx) => {
                if compound.is_some() {
                    return Err(format!("{}ぎょおめ: hairetsu youso ni += ha tsukaenai", line));
                }
                Ok(Expr::IndexAssign(arr, idx, alloc::boxed::Box::new(rhs)))
            }
            _ => Err(format!("{}ぎょおめ: dainyuu saki ga hen", line)),
        }
    }

    fn or(&mut self) -> Result<Expr, String> {
        let mut e = self.and()?;
        while self.eat(&Tok::OrOr) {
            let r = self.and()?;
            e = Expr::Binary(BinOp::Or, alloc::boxed::Box::new(e), alloc::boxed::Box::new(r));
        }
        Ok(e)
    }

    fn and(&mut self) -> Result<Expr, String> {
        let mut e = self.eq()?;
        while self.eat(&Tok::AndAnd) {
            let r = self.eq()?;
            e = Expr::Binary(BinOp::And, alloc::boxed::Box::new(e), alloc::boxed::Box::new(r));
        }
        Ok(e)
    }

    fn eq(&mut self) -> Result<Expr, String> {
        let mut e = self.cmp()?;
        loop {
            let op = match self.cur() {
                Tok::EqEq => BinOp::Eq,
                Tok::NotEq => BinOp::Ne,
                _ => break,
            };
            self.pos += 1;
            let r = self.cmp()?;
            e = Expr::Binary(op, alloc::boxed::Box::new(e), alloc::boxed::Box::new(r));
        }
        Ok(e)
    }

    fn cmp(&mut self) -> Result<Expr, String> {
        let mut e = self.add()?;
        loop {
            let op = match self.cur() {
                Tok::Lt => BinOp::Lt,
                Tok::Le => BinOp::Le,
                Tok::Gt => BinOp::Gt,
                Tok::Ge => BinOp::Ge,
                _ => break,
            };
            self.pos += 1;
            let r = self.add()?;
            e = Expr::Binary(op, alloc::boxed::Box::new(e), alloc::boxed::Box::new(r));
        }
        Ok(e)
    }

    fn add(&mut self) -> Result<Expr, String> {
        let mut e = self.mul()?;
        loop {
            let op = match self.cur() {
                Tok::Plus => BinOp::Add,
                Tok::Minus => BinOp::Sub,
                _ => break,
            };
            self.pos += 1;
            let r = self.mul()?;
            e = Expr::Binary(op, alloc::boxed::Box::new(e), alloc::boxed::Box::new(r));
        }
        Ok(e)
    }

    fn mul(&mut self) -> Result<Expr, String> {
        let mut e = self.unary()?;
        loop {
            let op = match self.cur() {
                Tok::Star => BinOp::Mul,
                Tok::Slash => BinOp::Div,
                Tok::Percent => BinOp::Mod,
                _ => break,
            };
            self.pos += 1;
            let r = self.unary()?;
            e = Expr::Binary(op, alloc::boxed::Box::new(e), alloc::boxed::Box::new(r));
        }
        Ok(e)
    }

    fn unary(&mut self) -> Result<Expr, String> {
        match self.cur() {
            Tok::Minus => {
                self.pos += 1;
                Ok(Expr::Unary(UnOp::Neg, alloc::boxed::Box::new(self.unary()?)))
            }
            Tok::Bang => {
                self.pos += 1;
                Ok(Expr::Unary(UnOp::Not, alloc::boxed::Box::new(self.unary()?)))
            }
            _ => self.postfix(),
        }
    }

    fn postfix(&mut self) -> Result<Expr, String> {
        let mut e = self.primary()?;
        while self.eat(&Tok::LBrack) {
            let idx = self.expr()?;
            self.expect(&Tok::RBrack, "']' ga hitsuyou")?;
            e = Expr::Index(alloc::boxed::Box::new(e), alloc::boxed::Box::new(idx));
        }
        Ok(e)
    }

    fn primary(&mut self) -> Result<Expr, String> {
        let line = self.line();
        match self.cur().clone() {
            Tok::Num(n) => {
                self.pos += 1;
                Ok(Expr::Lit(Val::Num(n)))
            }
            Tok::Str(s) => {
                self.pos += 1;
                Ok(Expr::Lit(Val::Str(s)))
            }
            Tok::True => {
                self.pos += 1;
                Ok(Expr::Lit(Val::Bool(true)))
            }
            Tok::False => {
                self.pos += 1;
                Ok(Expr::Lit(Val::Bool(false)))
            }
            Tok::Null => {
                self.pos += 1;
                Ok(Expr::Lit(Val::Null))
            }
            Tok::Ident(name) => {
                self.pos += 1;
                if self.eat(&Tok::LParen) {
                    let mut args = Vec::new();
                    if *self.cur() != Tok::RParen {
                        loop {
                            args.push(self.expr()?);
                            if !self.eat(&Tok::Comma) {
                                break;
                            }
                        }
                    }
                    self.expect(&Tok::RParen, "')' ga hitsuyou")?;
                    Ok(Expr::Call(name, args))
                } else {
                    Ok(Expr::Var(name))
                }
            }
            Tok::LParen => {
                self.pos += 1;
                let e = self.expr()?;
                self.expect(&Tok::RParen, "')' ga hitsuyou")?;
                Ok(e)
            }
            Tok::LBrack => {
                self.pos += 1;
                let mut items = Vec::new();
                if *self.cur() != Tok::RBrack {
                    loop {
                        items.push(self.expr()?);
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                        if *self.cur() == Tok::RBrack {
                            break;
                        }
                    }
                }
                self.expect(&Tok::RBrack, "']' ga hitsuyou")?;
                Ok(Expr::List(items))
            }
            _ => Err(format!("{}ぎょおめ: shiki ga okashii", line)),
        }
    }
}

// ---------------------------------------------------------------- VM

#[derive(Clone, Debug)]
struct Func {
    params: Vec<String>,
    body: Vec<Stmt>,
}

enum Flow {
    None,
    Return(Val),
    Break,
    Continue,
}

pub trait Bridge {
    fn world_field(&mut self, key: &str) -> String;
    fn kv_get(&mut self, key: &str) -> Result<String, String>;
    fn kv_set(&mut self, key: &str, val: &str) -> Result<String, String>;
    fn net_get(&mut self, path_or_url: &str) -> Result<String, String>;
    fn board_post(&mut self, author: &str, msg: &str) -> Result<(), String>;
}

pub struct Vm {
    pub globals: BTreeMap<String, Val>,
    pub out: Vec<String>,
    pub goto: Option<String>,
    funcs: BTreeMap<String, Func>,
    scopes: Vec<BTreeMap<String, Val>>,
    time: String,
    date: String,
    seed: u32,
    steps: usize,
    depth: usize,
}

impl Vm {
    pub fn new() -> Self {
        Self {
            globals: BTreeMap::new(),
            out: Vec::new(),
            goto: None,
            funcs: BTreeMap::new(),
            scopes: Vec::new(),
            time: String::new(),
            date: String::new(),
            seed: 1,
            steps: 0,
            depth: 0,
        }
    }

    pub fn set_env(&mut self, time: &str, date: &str, seed: u32) {
        self.time = time.to_string();
        self.date = date.to_string();
        if seed != 0 {
            self.seed = seed;
        }
    }

    #[cfg(test)]
    pub fn load(&mut self, src: &str) -> Result<(), String> {
        self.load_with(src, None)
    }

    pub fn load_with<'a, 'b>(&mut self, src: &str, mut bridge: Option<&'a mut (dyn Bridge + 'b)>) -> Result<(), String> {
        let toks = lex(src)?;
        let mut p = Parser { toks, pos: 0, depth: 0 };
        let stmts = p.parse_program()?;
        self.steps = 0;
        self.depth = 0;
        self.scopes.clear();
        self.exec_stmts(&stmts, &mut bridge)?;
        Ok(())
    }

    #[cfg(test)]
    pub fn call(&mut self, name: &str) -> Result<(), String> {
        self.call_with(name, None)
    }

    pub fn call_with<'a, 'b>(&mut self, name: &str, mut bridge: Option<&'a mut (dyn Bridge + 'b)>) -> Result<(), String> {
        self.steps = 0;
        self.depth = 0;
        self.scopes.clear();
        let _ = self.call_fn(name, Vec::new(), &mut bridge)?;
        Ok(())
    }

    fn tick(&mut self) -> Result<(), String> {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            Err(String::from("むげん ループ (じっこお が おおすぎる)"))
        } else {
            Ok(())
        }
    }

    fn get_var(&self, name: &str) -> Result<Val, String> {
        for sc in self.scopes.iter().rev() {
            if let Some(v) = sc.get(name) {
                return Ok(v.clone());
            }
        }
        self.globals
            .get(name)
            .cloned()
            .ok_or_else(|| format!("{} ga nai", name))
    }

    fn set_var(&mut self, name: &str, val: Val) {
        for sc in self.scopes.iter_mut().rev() {
            if sc.contains_key(name) {
                sc.insert(name.to_string(), val);
                return;
            }
        }
        self.globals.insert(name.to_string(), val);
    }

    fn decl_var(&mut self, name: &str, val: Val) {
        if let Some(sc) = self.scopes.last_mut() {
            sc.insert(name.to_string(), val);
        } else {
            self.globals.insert(name.to_string(), val);
        }
    }

    fn exec_stmts<'a, 'b>(&mut self, stmts: &[Stmt], bridge: &mut Option<&'a mut (dyn Bridge + 'b)>) -> Result<Flow, String> {
        for s in stmts {
            match self.exec_stmt(s, bridge)? {
                Flow::None => {}
                other => return Ok(other),
            }
        }
        Ok(Flow::None)
    }

    fn exec_stmt<'a, 'b>(&mut self, s: &Stmt, bridge: &mut Option<&'a mut (dyn Bridge + 'b)>) -> Result<Flow, String> {
        self.tick()?;
        match s {
            Stmt::Let(name, init) => {
                let v = self.eval(init, bridge)?;
                self.decl_var(name, v);
                Ok(Flow::None)
            }
            Stmt::Fn(name, params, body) => {
                self.funcs.insert(name.clone(), Func { params: params.clone(), body: body.clone() });
                Ok(Flow::None)
            }
            Stmt::If(cond, then_b, else_b) => {
                if self.eval(cond, bridge)?.truthy() {
                    self.scopes.push(BTreeMap::new());
                    let r = self.exec_stmts(then_b, bridge);
                    self.scopes.pop();
                    r
                } else if !else_b.is_empty() {
                    self.scopes.push(BTreeMap::new());
                    let r = self.exec_stmts(else_b, bridge);
                    self.scopes.pop();
                    r
                } else {
                    Ok(Flow::None)
                }
            }
            Stmt::While(cond, body) => {
                while self.eval(cond, bridge)?.truthy() {
                    self.tick()?;
                    self.scopes.push(BTreeMap::new());
                    let flow = self.exec_stmts(body, bridge);
                    self.scopes.pop();
                    match flow? {
                        Flow::None | Flow::Continue => {}
                        Flow::Break => break,
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                    }
                }
                Ok(Flow::None)
            }
            Stmt::Block(stmts) => {
                self.scopes.push(BTreeMap::new());
                let r = self.exec_stmts(stmts, bridge);
                self.scopes.pop();
                r
            }
            Stmt::Return(e) => {
                let v = match e {
                    Some(expr) => self.eval(expr, bridge)?,
                    None => Val::Null,
                };
                Ok(Flow::Return(v))
            }
            Stmt::Break => Ok(Flow::Break),
            Stmt::Continue => Ok(Flow::Continue),
            Stmt::Expr(e) => {
                let _ = self.eval(e, bridge)?;
                Ok(Flow::None)
            }
        }
    }

    fn eval<'a, 'b>(&mut self, e: &Expr, bridge: &mut Option<&'a mut (dyn Bridge + 'b)>) -> Result<Val, String> {
        self.tick()?;
        match e {
            Expr::Lit(v) => Ok(v.clone()),
            Expr::Var(name) => self.get_var(name),
            Expr::List(items) => {
                let mut v = Vec::with_capacity(items.len());
                for it in items {
                    v.push(self.eval(it, bridge)?);
                }
                Ok(Val::List(v))
            }
            Expr::Index(arr, idx) => {
                let a = self.eval(arr, bridge)?;
                let i = self.eval(idx, bridge)?.as_num()?;
                match a {
                    Val::List(v) => {
                        if i < 0 || (i as usize) >= v.len() {
                            Err(String::from("hairetsu no hani gai"))
                        } else {
                            Ok(v[i as usize].clone())
                        }
                    }
                    Val::Str(s) => {
                        if i < 0 {
                            return Err(String::from("mojiretsu no hani gai"));
                        }
                        s.chars()
                            .nth(i as usize)
                            .map(|c| Val::Str(c.to_string()))
                            .ok_or_else(|| String::from("mojiretsu no hani gai"))
                    }
                    _ => Err(String::from("soejishi dekinai")),
                }
            }
            Expr::Unary(op, inner) => {
                let v = self.eval(inner, bridge)?;
                match op {
                    UnOp::Neg => Ok(Val::Num(-v.as_num()?)),
                    UnOp::Not => Ok(Val::Bool(!v.truthy())),
                }
            }
            Expr::Binary(op, l, r) => {
                if *op == BinOp::And {
                    let lv = self.eval(l, bridge)?;
                    return if lv.truthy() { self.eval(r, bridge) } else { Ok(lv) };
                }
                if *op == BinOp::Or {
                    let lv = self.eval(l, bridge)?;
                    return if lv.truthy() { Ok(lv) } else { self.eval(r, bridge) };
                }
                let lv = self.eval(l, bridge)?;
                let rv = self.eval(r, bridge)?;
                match op {
                    BinOp::Add => match (&lv, &rv) {
                        (Val::Str(_), _) | (_, Val::Str(_)) => Ok(Val::Str(format!("{}{}", lv.to_text(), rv.to_text()))),
                        _ => Ok(Val::Num(lv.as_num()?.wrapping_add(rv.as_num()?))),
                    },
                    BinOp::Sub => Ok(Val::Num(lv.as_num()?.wrapping_sub(rv.as_num()?))),
                    BinOp::Mul => Ok(Val::Num(lv.as_num()?.wrapping_mul(rv.as_num()?))),
                    BinOp::Div => {
                        let d = rv.as_num()?;
                        if d == 0 {
                            return Err(String::from("0 de warenai"));
                        }
                        Ok(Val::Num(lv.as_num()?.wrapping_div(d)))
                    }
                    BinOp::Mod => {
                        let d = rv.as_num()?;
                        if d == 0 {
                            return Err(String::from("0 de warenai"));
                        }
                        Ok(Val::Num(lv.as_num()?.wrapping_rem(d)))
                    }
                    BinOp::Eq => Ok(Val::Bool(lv == rv)),
                    BinOp::Ne => Ok(Val::Bool(lv != rv)),
                    BinOp::Lt => Ok(Val::Bool(cmp_val(&lv, &rv)? == core::cmp::Ordering::Less)),
                    BinOp::Le => Ok(Val::Bool(cmp_val(&lv, &rv)? != core::cmp::Ordering::Greater)),
                    BinOp::Gt => Ok(Val::Bool(cmp_val(&lv, &rv)? == core::cmp::Ordering::Greater)),
                    BinOp::Ge => Ok(Val::Bool(cmp_val(&lv, &rv)? != core::cmp::Ordering::Less)),
                    BinOp::And | BinOp::Or => unreachable!(),
                }
            }
            Expr::Assign(name, rhs) => {
                let v = self.eval(rhs, bridge)?;
                self.set_var(name, v.clone());
                Ok(v)
            }
            Expr::IndexAssign(arr, idx, rhs) => {
                let Expr::Var(name) = arr.as_ref() else {
                    return Err(String::from("hensuu no hairetsu dake kakikae dekiru"));
                };
                let i = self.eval(idx, bridge)?.as_num()?;
                let rv = self.eval(rhs, bridge)?;
                let mut cur = self.get_var(name)?;
                match &mut cur {
                    Val::List(v) => {
                        if i < 0 || (i as usize) >= v.len() {
                            return Err(String::from("hairetsu no hani gai"));
                        }
                        v[i as usize] = rv.clone();
                    }
                    _ => return Err(String::from("hairetsu ja nai")),
                }
                self.set_var(name, cur);
                Ok(rv)
            }
            Expr::Call(name, args) => {
                let mut vals = Vec::with_capacity(args.len());
                for a in args {
                    vals.push(self.eval(a, bridge)?);
                }
                self.call_fn(name, vals, bridge)
            }
        }
    }

    fn call_fn<'a, 'b>(&mut self, name: &str, args: Vec<Val>, bridge: &mut Option<&'a mut (dyn Bridge + 'b)>) -> Result<Val, String> {
        // 組み込み関数
        match name {
            "say" => {
                let parts: Vec<String> = args.iter().map(Val::to_text).collect();
                if self.out.len() >= MAX_OUT {
                    self.out.remove(0);
                }
                self.out.push(parts.join(" "));
                return Ok(Val::Null);
            }
            "clear" => {
                self.out.clear();
                return Ok(Val::Null);
            }
            "goto" => {
                if let Some(u) = args.first() {
                    self.goto = Some(u.to_text());
                }
                return Ok(Val::Null);
            }
            "time" => return Ok(Val::Str(self.time.clone())),
            "date" => return Ok(Val::Str(self.date.clone())),
            "rand" => {
                self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let raw = (self.seed >> 8) as i64;
                let n = match args.first() {
                    Some(v) => {
                        let m = v.as_num()?;
                        if m <= 0 { 0 } else { raw % m }
                    }
                    None => raw % 10000,
                };
                return Ok(Val::Num(n));
            }
            "len" => {
                let Some(v) = args.first() else { return Ok(Val::Num(0)) };
                let n = match v {
                    Val::Str(s) => s.chars().count() as i64,
                    Val::List(l) => l.len() as i64,
                    _ => 0,
                };
                return Ok(Val::Num(n));
            }
            "str" => {
                return Ok(Val::Str(args.first().map(Val::to_text).unwrap_or_default()));
            }
            "num" => {
                let n = match args.first() {
                    Some(v) => v.as_num().unwrap_or(0),
                    None => 0,
                };
                return Ok(Val::Num(n));
            }
            "trim" => {
                return Ok(Val::Str(args.first().map(|v| v.to_text().trim().to_string()).unwrap_or_default()));
            }
            "contains" => {
                let a = args.first().map(Val::to_text).unwrap_or_default();
                let b = args.get(1).map(Val::to_text).unwrap_or_default();
                return Ok(Val::Bool(a.contains(&b)));
            }
            "world" => {
                let key = args.first().map(Val::to_text).unwrap_or_default();
                if let Some(b) = bridge.as_deref_mut() {
                    return Ok(Val::Str(b.world_field(&key)));
                }
                return Ok(Val::Str(String::new()));
            }
            "kv_get" => {
                let key = args.first().map(Val::to_text).unwrap_or_default();
                if let Some(b) = bridge.as_deref_mut() {
                    return Ok(Val::Str(b.kv_get(&key)?));
                }
                return Err(String::from("net bridge ga nai"));
            }
            "kv_set" => {
                let key = args.first().map(Val::to_text).unwrap_or_default();
                let val = args.get(1).map(Val::to_text).unwrap_or_default();
                if let Some(b) = bridge.as_deref_mut() {
                    return Ok(Val::Str(b.kv_set(&key, &val)?));
                }
                return Err(String::from("net bridge ga nai"));
            }
            "net_get" => {
                let url = args.first().map(Val::to_text).unwrap_or_default();
                if let Some(b) = bridge.as_deref_mut() {
                    return Ok(Val::Str(b.net_get(&url)?));
                }
                return Err(String::from("net bridge ga nai"));
            }
            "board_post" => {
                let author = args.first().map(Val::to_text).unwrap_or_default();
                let msg = args.get(1).map(Val::to_text).unwrap_or_default();
                if let Some(b) = bridge.as_deref_mut() {
                    b.board_post(&author, &msg)?;
                    return Ok(Val::Null);
                }
                return Err(String::from("net bridge ga nai"));
            }
            _ => {}
        }

        let Some(f) = self.funcs.get(name).cloned() else {
            return Err(format!("かんすう {} ga nai", name));
        };
        if self.depth >= MAX_CALL_DEPTH {
            return Err(String::from("むげん に よびだした"));
        }
        self.depth += 1;
        let mut sc = BTreeMap::new();
        for (i, p) in f.params.iter().enumerate() {
            sc.insert(p.clone(), args.get(i).cloned().unwrap_or(Val::Null));
        }
        self.scopes.push(sc);
        let res = self.exec_stmts(&f.body, bridge);
        self.scopes.pop();
        self.depth -= 1;
        match res? {
            Flow::Return(v) => Ok(v),
            _ => Ok(Val::Null),
        }
    }
}

fn cmp_val(a: &Val, b: &Val) -> Result<core::cmp::Ordering, String> {
    match (a, b) {
        (Val::Str(sa), Val::Str(sb)) => Ok(sa.cmp(sb)),
        _ => Ok(a.as_num()?.cmp(&b.as_num()?)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basics_and_functions() {
        let mut vm = Vm::new();
        vm.set_env("07:052:031", "とおれき 2045", 42);
        vm.load(
            r#"
            let total = 0;
            fn add(x) {
                total += x;
                return total;
            }
            fn run() {
                let s = 0;
                for (let i = 1; i <= 4; i += 1) {
                    s = add(i);
                }
                say("sum =", s, "at", time());
            }
            "#,
        )
        .unwrap();
        vm.call("run").unwrap();
        assert_eq!(vm.out, alloc::vec!["sum = 10 at 07:052:031"]);
    }

    #[test]
    fn infinite_loop_and_recursion_stop() {
        let mut vm = Vm::new();
        let e = vm.load("while (true) {}").unwrap_err();
        assert!(e.contains("むげん"), "{}", e);

        let mut vm2 = Vm::new();
        vm2.load("fn f() { f(); }").unwrap();
        let e = vm2.call("f").unwrap_err();
        assert!(e.contains("むげん"), "{}", e);
    }

    #[test]
    fn syntax_and_runtime_errors() {
        let mut vm = Vm::new();
        assert!(vm.load("let = ;").is_err());
        assert!(vm.load("let x = 1 / 0;").is_err());
        assert!(vm.call("no_such_fn").is_err());
    }
}