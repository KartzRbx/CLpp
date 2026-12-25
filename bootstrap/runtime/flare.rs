//! `.flare` contracts (Cluaupp's typed remotes) for the checker and the editor.
//!
//! A contract is read into the same index a linked `.clp` file gives: one def
//! per message and one enum class per enum. The methods a message gains (`Fire`,
//! `Connect`...) live in a def of their own, `static BuyItem`, like the static
//! members of a Roblox type. Cluaupp has the reader that generates code; the
//! rules here must say the same.

use crate::analysis::{Diag, FileIndex, Severity, Sym, SymKind};
use crate::ast::Pos;
use crate::roblox::{self, Api};
use std::path::Path;

const BLOCKS: &[(&str, &str)] = &[
    ("event", "a message without an answer"),
    ("query", "a question from the client, with an answer"),
    ("struct", "fields used inside other messages"),
    ("enum", "a list of options"),
];
const OPTIONS: &[(&str, &str)] = &[
    ("from", "who sends it: Client or Server"),
    ("data", "the fields of the message"),
    ("rate", "messages per second each player may send (60)"),
    ("reliable", "false: may be lost, arrives sooner"),
    ("returns", "the type of the answer"),
];
/// A name, the type arguments it takes and what it is.
const TYPES: &[(&str, usize, &str)] = &[
    ("u8", 0, "0 .. 255, 1 byte"),
    ("u16", 0, "0 .. 65535, 2 bytes"),
    ("u32", 0, "0 .. 4294967295, 4 bytes"),
    ("i8", 0, "-128 .. 127, 1 byte"),
    ("i16", 0, "-32768 .. 32767, 2 bytes"),
    ("i32", 0, "whole number, 4 bytes"),
    ("number", 0, "whole number, 8 bytes"),
    ("f32", 0, "fraction, 4 bytes"),
    ("f64", 0, "fraction, 8 bytes"),
    ("float", 0, "fraction, 8 bytes"),
    ("bool", 0, "true or false"),
    ("string", 0, "text, up to 1000 characters without a limit"),
    ("array", 1, "array<T>, up to 1000 items without a limit"),
    ("optional", 1, "optional<T>: a T or null"),
    ("dictionary", 2, "dictionary<K, V>"),
];
/// Roblox data types that can be sent.
const DATA: &[&str] = &["Vector3", "Vector2", "CFrame", "Color3"];
/// A field with one of these names would hide the method.
const METHODS: &[&str] = &["Fire", "FireAll", "FireList", "FireExcept", "Connect", "Once", "Invoke", "On"];

pub fn is_contract(path: &Path) -> bool {
    path.extension().map(|e| e == "flare").unwrap_or(false)
}

/// The def with the methods of a message.
pub fn holder(message: &str) -> String {
    format!("static {}", message)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Word,
    Number,
    Mark,
    End,
}

#[derive(Clone)]
struct Token {
    text: String,
    kind: Kind,
    line: usize,
    col: usize,
    /// First of its line: where reading starts again after an error.
    starts: bool,
}

#[derive(Clone)]
struct Shape {
    name: String,
    args: Vec<Shape>,
    limits: Option<(String, String)>,
    at: Token,
}

struct Field {
    name: String,
    ty: Shape,
    at: Token,
}

struct Message {
    kind: &'static str,
    name: String,
    /// "client" or "server".
    from: &'static str,
    fields: Vec<Field>,
    returns: Option<Shape>,
    at: Token,
    end: usize,
}

struct Choice {
    name: String,
    values: Vec<Token>,
    at: Token,
    end: usize,
}

#[derive(Default)]
struct Contract {
    messages: Vec<Message>,
    enums: Vec<Choice>,
    diags: Vec<Diag>,
}

fn split(text: &str, diags: &mut Vec<Diag>) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut last = 1;
    for (n, raw) in text.split('\n').enumerate() {
        last = n + 1;
        let c: Vec<char> = raw.chars().collect();
        let at = |i: usize| c.get(i).copied().unwrap_or('\0');
        let letter = |i: usize| at(i).is_ascii_alphabetic() || at(i) == '_';
        let mut starts = true;
        let mut i = 0;
        while i < c.len() {
            if at(i).is_whitespace() {
                i += 1;
                continue;
            }
            if at(i) == '<' && at(i + 1) == '<' {
                break;
            }
            let from = i;
            let kind = if letter(i) {
                while letter(i) || at(i).is_ascii_digit() || (at(i) == '.' && letter(i + 1)) {
                    i += 1;
                }
                Kind::Word
            } else if at(i).is_ascii_digit() || (at(i) == '-' && at(i + 1).is_ascii_digit()) {
                i += 1;
                let mut dot = false;
                while at(i).is_ascii_digit() || (at(i) == '.' && !dot && at(i + 1).is_ascii_digit()) {
                    dot |= at(i) == '.';
                    i += 1;
                }
                Kind::Number
            } else if at(i) == '.' && at(i + 1) == '.' {
                i += 2;
                Kind::Mark
            } else {
                i += 1;
                Kind::Mark
            };
            let token = Token { text: c[from..i].iter().collect(), kind, line: n + 1, col: from + 1, starts };
            if kind == Kind::Mark && token.text != ".." && !"{}()<>:,".contains(&token.text) {
                diags.push(error(&token, format!("unexpected '{}'", token.text), None));
                continue;
            }
            tokens.push(token);
            starts = false;
        }
    }
    tokens.push(Token { text: String::new(), kind: Kind::End, line: last, col: 1, starts: true });
    tokens
}

fn error(at: &Token, message: String, help: Option<String>) -> Diag {
    Diag { line: at.line, col: at.col, len: at.text.chars().count().max(1), severity: Severity::Error, message, help }
}

fn closest<'a>(name: &str, known: impl IntoIterator<Item = &'a str>) -> Option<String> {
    crate::diag::closest(name, known).map(|c| format!("did you mean '{}'?", c))
}

/// A broken block: its error was already written.
struct Broken;
type Read<T> = Result<T, Broken>;

struct Reader {
    tokens: Vec<Token>,
    at: usize,
    out: Contract,
}

impl Reader {
    fn now(&self) -> &Token {
        &self.tokens[self.at]
    }

    fn next(&mut self) -> Token {
        let token = self.tokens[self.at].clone();
        if self.at + 1 < self.tokens.len() {
            self.at += 1;
        }
        token
    }

    fn problem(&mut self, at: &Token, message: String, help: Option<String>) {
        self.out.diags.push(error(at, message, help));
    }

    fn fail<T>(&mut self, wanted: &str) -> Read<T> {
        let now = self.now().clone();
        let seen = if now.kind == Kind::End { "the end of the file".to_string() } else { format!("'{}'", now.text) };
        self.problem(&now, format!("expected {}, got {}", wanted, seen), None);
        Err(Broken)
    }

    fn take(&mut self, mark: &str) -> bool {
        let found = self.now().text == mark;
        if found {
            self.next();
        }
        found
    }

    fn expect(&mut self, mark: &str) -> Read<()> {
        if self.take(mark) { Ok(()) } else { self.fail(&format!("'{}'", mark)) }
    }

    fn one(&mut self, kind: Kind, wanted: &str) -> Read<Token> {
        if self.now().kind == kind { Ok(self.next()) } else { self.fail(wanted) }
    }

    fn shape(&mut self) -> Read<Shape> {
        let at = self.one(Kind::Word, "a type")?;
        let mut shape = Shape { name: at.text.clone(), args: Vec::new(), limits: None, at };
        if self.take("<") {
            shape.args.push(self.shape()?);
            while self.take(",") {
                shape.args.push(self.shape()?);
            }
            self.expect(">")?;
        }
        if self.take("(") {
            let low = self.one(Kind::Number, "a number")?.text;
            self.expect("..")?;
            let high = self.one(Kind::Number, "a number")?.text;
            self.expect(")")?;
            shape.limits = Some((low, high));
        }
        Ok(shape)
    }

    /// The comma is optional at the end of a line.
    fn separator(&mut self) -> Read<()> {
        if self.take(",") || self.now().text == "}" || self.now().starts { Ok(()) } else { self.fail("',' or '}'") }
    }

    fn fields(&mut self) -> Read<Vec<Field>> {
        let mut fields = Vec::new();
        self.expect("{")?;
        while !self.take("}") {
            let at = self.one(Kind::Word, "the name of a field")?;
            self.expect(":")?;
            let ty = self.shape()?;
            fields.push(Field { name: at.text.clone(), ty, at });
            self.separator()?;
        }
        Ok(fields)
    }

    fn exchange(&mut self, kind: &'static str) -> Read<()> {
        let at = self.one(Kind::Word, "a name")?;
        let mut from = if kind == "query" { "client" } else { "" };
        let (mut fields, mut returns, mut rate) = (Vec::new(), None, None);
        let mut given: Vec<String> = Vec::new();
        self.expect("{")?;
        while self.now().text != "}" {
            let option = self.one(Kind::Word, "from, data, rate, reliable or returns")?;
            if !OPTIONS.iter().any(|(n, _)| *n == option.text) {
                self.problem(&option, format!("there is no option '{}'", option.text), closest(&option.text, OPTIONS.iter().map(|(n, _)| *n)));
                return Err(Broken);
            }
            if given.contains(&option.text) {
                self.problem(&option, format!("'{}' appears twice in {}", option.text, at.text), None);
            }
            given.push(option.text.clone());
            self.expect(":")?;
            match option.text.as_str() {
                "data" => fields = self.fields()?,
                "rate" => rate = Some((option.clone(), self.one(Kind::Number, "a number")?)),
                "returns" => returns = Some(self.shape()?),
                "from" => {
                    let side = self.one(Kind::Word, "Client or Server")?;
                    from = if side.text == "Server" { "server" } else { "client" };
                    if side.text != "Server" && side.text != "Client" {
                        self.problem(&side, format!("from is Client or Server, not '{}'", side.text), None);
                    }
                }
                _ => {
                    let value = self.one(Kind::Word, "true or false")?;
                    if value.text != "true" && value.text != "false" {
                        self.problem(&value, format!("reliable is true or false, not '{}'", value.text), None);
                    }
                }
            }
            self.take(",");
            if kind == "query" && (option.text == "from" || option.text == "reliable") {
                self.problem(&option, format!("a query has no '{}': the client always asks", option.text), None);
            } else if kind == "event" && option.text == "returns" {
                self.problem(&option, "an event has no 'returns'".into(), Some("use a query for something with an answer".into()));
            }
        }
        let end = self.next().line;
        if from.is_empty() {
            self.problem(&at, format!("{} needs 'from: Client' or 'from: Server'", at.text), None);
            from = "client";
        }
        if kind == "query" && returns.is_none() {
            self.problem(&at, format!("{} needs 'returns: type'", at.text), None);
        }
        if let Some((option, value)) = rate {
            if from == "server" {
                self.problem(&option, format!("'rate' limits what the client sends, and {} comes from the server", at.text), None);
            } else if value.text.parse::<f64>().unwrap_or(0.0) <= 0.0 {
                self.problem(&value, "rate must be greater than zero".into(), None);
            }
        }
        self.out.messages.push(Message { kind, name: at.text.clone(), from, fields, returns, at, end });
        Ok(())
    }

    fn choice(&mut self) -> Read<()> {
        let at = self.one(Kind::Word, "the name of the enum")?;
        let mut values: Vec<Token> = Vec::new();
        self.expect("{")?;
        while self.now().text != "}" {
            let value = self.one(Kind::Word, "a value of the enum")?;
            if values.iter().any(|v| v.text == value.text) {
                self.problem(&value, format!("{} has '{}' twice", at.text, value.text), None);
            }
            values.push(value);
            self.separator()?;
        }
        let end = self.next().line;
        if values.is_empty() || values.len() > 255 {
            self.problem(&at, format!("{} needs from 1 to 255 values", at.text), None);
        }
        self.out.enums.push(Choice { name: at.text.clone(), values, at, end });
        Ok(())
    }

    fn block(&mut self) -> Read<()> {
        let start = self.now().clone();
        let Some((kind, _)) = BLOCKS.iter().find(|(b, _)| *b == start.text) else {
            return self.fail("event, query, struct or enum");
        };
        self.next();
        match *kind {
            "enum" => self.choice(),
            "struct" => {
                let at = self.one(Kind::Word, "the name of the struct")?;
                let fields = self.fields()?;
                let end = self.tokens[self.at.saturating_sub(1)].line;
                self.out.messages.push(Message { kind: "struct", name: at.text.clone(), from: "", fields, returns: None, at, end });
                Ok(())
            }
            kind => self.exchange(kind),
        }
    }

    /// `word Name {` at the start of a line: a block, known or not.
    fn is_block(&self) -> bool {
        let now = self.now();
        let after = |n: usize| self.tokens.get(self.at + n);
        now.starts
            && now.kind == Kind::Word
            && (BLOCKS.iter().any(|(b, _)| *b == now.text)
                || (after(1).map(|t| t.kind == Kind::Word).unwrap_or(false) && after(2).map(|t| t.text == "{").unwrap_or(false)))
    }

    fn file(&mut self) {
        while self.now().kind != Kind::End {
            if self.block().is_err() {
                self.next();
                while self.now().kind != Kind::End && !self.is_block() {
                    self.next();
                }
            }
        }
    }
}

/// Names, types and limits, once the whole file was read.
struct Check<'a> {
    contract: &'a Contract,
    api: Option<&'a Api>,
    diags: Vec<Diag>,
}

impl Check<'_> {
    fn error(&mut self, at: &Token, message: String, help: Option<String>) {
        self.diags.push(error(at, message, help));
    }

    fn limits(&mut self, shape: &Shape) {
        let Some((low, high)) = &shape.limits else { return };
        let (from, to) = (low.parse::<f64>().unwrap_or(0.0), high.parse::<f64>().unwrap_or(0.0));
        let written = format!("{}..{}", low, high);
        if from > to {
            self.error(&shape.at, format!("the limit {} is backwards", written), None);
        }
        let whole = !low.contains('.') && !high.contains('.');
        let range = match shape.name.as_str() {
            "u8" => (0.0, 255.0),
            "u16" => (0.0, 65535.0),
            "u32" => (0.0, 4294967295.0),
            "i8" => (-128.0, 127.0),
            "i16" => (-32768.0, 32767.0),
            "i32" => (-2147483648.0, 2147483647.0),
            "number" => (-9007199254740991.0, 9007199254740991.0),
            "f32" | "f64" | "float" => return,
            "string" | "array" | "dictionary" => {
                if !whole || from < 0.0 || to > 65535.0 {
                    self.error(&shape.at, format!("the size of {} goes from 0 to 65535", shape.name), None);
                }
                return;
            }
            _ => return self.error(&shape.at, format!("{} takes no limit", shape.name), None),
        };
        if !whole {
            self.error(&shape.at, format!("{} is a whole number: its limit has no '.'", shape.name), None);
        } else if from < range.0 || to > range.1 {
            self.error(&shape.at, format!("{} goes from {} to {}: the limit {} does not fit", shape.name, range.0, range.1, written), None);
        }
    }

    fn unknown(&mut self, shape: &Shape) {
        let name = shape.name.as_str();
        let habit = match name.to_lowercase().as_str() {
            "int" | "integer" => Some("whole numbers are i32, u8, u16... or number"),
            "double" => Some("fractions are f32 or f64"),
            "boolean" => Some("true/false is 'bool'"),
            "i64" | "u64" => Some("use 'number', a whole number of up to 53 bits"),
            "f16" => Some("use 'f32'"),
            "any" => Some("a contract needs the exact type to check it"),
            _ => None,
        };
        let known = TYPES.iter().map(|(n, ..)| *n).chain(DATA.iter().copied()).chain(self.contract.messages.iter().map(|m| m.name.as_str())).chain(self.contract.enums.iter().map(|e| e.name.as_str()));
        let help = habit.map(String::from).or_else(|| closest(name, known.chain(self.api.iter().flat_map(|a| a.types().map(|s| s.name.as_str())))));
        self.error(&shape.at, format!("unknown type '{}'", name), help);
    }

    fn shape(&mut self, shape: &Shape) {
        let name = shape.name.as_str();
        let built_in = TYPES.iter().find(|(n, ..)| *n == name);
        let wanted = built_in.map(|(_, n, _)| *n).unwrap_or(0);
        if shape.args.len() != wanted {
            let message = if wanted == 0 { format!("{} takes no type between < >", name) } else { format!("{} needs {} type(s) between < >", name, wanted) };
            return self.error(&shape.at, message, None);
        }
        self.limits(shape);
        let message = self.contract.messages.iter().find(|m| m.name == name);
        if let Some(m) = message.filter(|m| m.kind != "struct") {
            self.error(&shape.at, format!("{} is {} {}", name, if m.kind == "event" { "an" } else { "a" }, m.kind), Some("make a struct to use it as a field".into()));
        }
        if built_in.is_none() && message.is_none() && !self.contract.enums.iter().any(|e| e.name == name) && !DATA.contains(&name) {
            match self.api {
                None if name.starts_with(|c: char| c.is_lowercase()) => self.unknown(shape),
                None => {}
                Some(api) => match api.find(name) {
                    Some(s) if s.kind == SymKind::Enum || is_class(api, s) => {}
                    Some(_) => self.error(&shape.at, format!("a contract cannot send {}", name), Some("send its parts".into())),
                    None => self.unknown(shape),
                },
            }
        }
        for arg in &shape.args {
            if arg.name == "optional" {
                match name {
                    "optional" => self.error(&arg.at, "optional inside optional changes nothing".into(), None),
                    "array" => self.error(&arg.at, "an array holds no nulls".into(), Some("take the optional out".into())),
                    _ => self.error(&arg.at, "a dictionary holds no nulls".into(), Some("take the optional out".into())),
                }
            }
            self.shape(arg);
        }
        if let ("dictionary", Some(key)) = (name, shape.args.first()) {
            let number = TYPES.iter().take(10).any(|(n, ..)| *n == key.name);
            if key.name != "string" && !number && key.name != "Player" {
                self.error(&key.at, format!("the key of a dictionary is a string, a number or a Player, not {}", key.name), None);
            }
        }
    }

    /// A struct inside itself without an optional or an array on the way.
    fn contains(&self, shape: &Shape, name: &str, seen: &mut Vec<String>) -> bool {
        let Some(m) = self.contract.messages.iter().find(|m| m.kind == "struct" && m.name == shape.name) else { return false };
        if shape.name == name {
            return true;
        }
        if seen.contains(&shape.name) {
            return false;
        }
        seen.push(shape.name.clone());
        m.fields.iter().any(|f| self.contains(&f.ty, name, seen))
    }

    fn name(&mut self, at: &Token, used: &mut Vec<String>) {
        if used.contains(&at.text) {
            self.error(at, format!("'{}' already exists in this contract", at.text), None);
        }
        if at.text.contains('.') || !at.text.starts_with(|c: char| c.is_ascii_uppercase()) {
            self.error(at, format!("'{}' must start with a capital letter and have no '.'", at.text), None);
        }
        if self.api.map(|a| a.find(&at.text).is_some()).unwrap_or(false) || at.text == "Flare" || at.text == "Clpp" {
            self.error(at, format!("'{}' is already a name of Roblox or Cluaupp", at.text), Some("choose another one".into()));
        }
        used.push(at.text.clone());
    }

    fn file(&mut self) {
        let contract = self.contract;
        let mut used = Vec::new();
        for e in &contract.enums {
            self.name(&e.at, &mut used);
        }
        for (i, m) in contract.messages.iter().enumerate() {
            self.name(&m.at, &mut used);
            if m.kind == "struct" && m.fields.is_empty() {
                self.error(&m.at, format!("{} needs at least one field", m.name), None);
            }
            if contract.messages[..i].iter().filter(|m| m.kind != "struct").count() == 255 && m.kind != "struct" {
                self.error(&m.at, "a contract has at most 255 events and queries".into(), Some("split it into two files".into()));
            }
            for (j, f) in m.fields.iter().enumerate() {
                if m.fields[..j].iter().any(|o| o.name == f.name) {
                    self.error(&f.at, format!("{} has the field '{}' twice", m.name, f.name), None);
                }
                if METHODS.contains(&f.name.as_str()) || f.name.starts_with("__") || f.name.contains('.') {
                    self.error(&f.at, format!("a field cannot be called '{}'", f.name), None);
                }
                self.shape(&f.ty);
                if m.kind == "struct" && self.contains(&f.ty, &m.name, &mut Vec::new()) {
                    self.error(&f.at, format!("{} contains itself", m.name), Some(format!("use optional<{}> or array<{}>", m.name, m.name)));
                }
            }
            if let Some(returns) = &m.returns {
                self.shape(returns);
            }
        }
    }
}

/// Is this a class of Roblox, and not a data type?
fn is_class(api: &Api, s: &Sym) -> bool {
    api.find(&s.name).is_some() && s.kind == SymKind::Def && !s.signature.starts_with("final ")
}

fn written(shape: &Shape) -> String {
    if shape.args.is_empty() {
        return shape.name.clone();
    }
    format!("{}<{}>", shape.name, shape.args.iter().map(written).collect::<Vec<_>>().join(", "))
}

fn limited(shape: &Shape) -> String {
    let args = if shape.args.is_empty() { String::new() } else { format!("<{}>", shape.args.iter().map(limited).collect::<Vec<_>>().join(", ")) };
    let limits = shape.limits.as_ref().map(|(a, b)| format!("({}..{})", a, b)).unwrap_or_default();
    format!("{}{}{}", shape.name, args, limits)
}

/// The contract as the index of a file, and what is wrong in it.
pub fn read(path: &Path, text: &str, api: Option<&std::sync::Arc<Api>>) -> (FileIndex, Vec<Diag>) {
    let mut out = Contract::default();
    let tokens = split(text, &mut out.diags);
    let mut reader = Reader { tokens, at: 0, out };
    reader.file();
    let mut contract = reader.out;
    let mut check = Check { contract: &contract, api: api.map(|a| a.as_ref()), diags: Vec::new() };
    check.file();
    let found = check.diags;
    contract.diags.extend(found);
    contract.diags.sort_by_key(|d| (d.line, d.col));

    let sym = |name: &str, kind: SymKind, at: &Token, signature: String, ty: Option<String>| Sym {
        name: name.to_string(),
        kind,
        pos: Pos { line: at.line, col: at.col },
        end_line: at.line,
        signature,
        docs: Vec::new(),
        exported: true,
        arity: None,
        ty,
        children: Vec::new(),
        params: Vec::new(),
        path: path.to_path_buf(),
    };
    let mut symbols = Vec::new();
    for e in &contract.enums {
        let mut s = sym(&e.name, SymKind::Enum, &e.at, format!("enum class {}", e.name), None);
        s.end_line = e.end;
        s.children = e.values.iter().map(|v| sym(&v.text, SymKind::Variant, v, format!("{}::{}", e.name, v.text), Some(e.name.clone()))).collect();
        symbols.push(s);
    }
    for m in &contract.messages {
        let from = match (m.kind, m.from) {
            ("event", side) => format!("event {} from the {}", m.name, side),
            (kind, _) => format!("{} {}", kind, m.name),
        };
        let mut def = sym(&m.name, SymKind::Def, &m.at, from.clone(), None);
        def.end_line = m.end;
        def.children = m.fields.iter().map(|f| sym(&f.name, SymKind::Field, &f.at, format!("{} {}", limited(&f.ty), f.name), Some(written(&f.ty)))).collect();
        symbols.push(def);
        if m.kind == "struct" {
            continue;
        }
        let mut methods = sym(&holder(&m.name), SymKind::Def, &m.at, from, None);
        methods.exported = false;
        methods.children = methods_of(m)
            .into_iter()
            .map(|(name, side, params, ret, doc)| {
                let mut s = sym(name, SymKind::Method, &m.at, format!("{} {}({})", ret, name, params.join(", ")), Some(ret));
                s.arity = Some(params.len());
                s.params = params;
                s.docs = vec![("desc".into(), format!("{} Only on the {}.", doc, side)), ("side".into(), side.into())];
                s
            })
            .collect();
        symbols.push(methods);
    }
    (FileIndex { path: path.to_path_buf(), symbols, links: Vec::new(), roblox: api.cloned(), side: "" }, contract.diags)
}

type Method = (&'static str, &'static str, Vec<String>, String, &'static str);

fn methods_of(m: &Message) -> Vec<Method> {
    let data: Vec<String> = if m.fields.is_empty() { Vec::new() } else { vec![m.name.clone()] };
    let with = |first: &str| std::iter::once(first.to_string()).chain(data.iter().cloned()).collect::<Vec<_>>();
    let received = if m.from == "client" { with("Player") } else { data.clone() };
    let handler = |ret: &str| vec![format!("func<{}>", received.iter().cloned().chain([ret.to_string()]).collect::<Vec<_>>().join(", "))];
    let void = || "void".to_string();
    let connection = || "RBXScriptConnection".to_string();
    if m.kind == "query" {
        let answer = m.returns.as_ref().map(written).unwrap_or_else(void);
        return vec![
            ("Invoke", "client", data.clone(), answer.clone(), "Asks the server and waits for the answer."),
            ("On", "server", handler(&answer), void(), "The function that answers."),
        ];
    }
    let (sends, listens) = if m.from == "client" { ("client", "server") } else { ("server", "client") };
    let mut methods: Vec<Method> = if m.from == "client" {
        vec![("Fire", sends, data.clone(), void(), "Sends it to the server.")]
    } else {
        vec![
            ("Fire", sends, with("Player"), void(), "Sends it to one player."),
            ("FireAll", sends, data.clone(), void(), "Sends it to every player."),
            ("FireList", sends, with("array<Player>"), void(), "Sends it to some players."),
            ("FireExcept", sends, with("Player"), void(), "Sends it to every player but one."),
        ]
    };
    methods.push(("Connect", listens, handler("void"), connection(), "Runs the function for every message, already checked."));
    methods.push(("Once", listens, handler("void"), connection(), "Runs the function for the next message only."));
    methods
}

/// The side a method of a message can be called on.
pub fn side_of(method: &Sym) -> Option<&str> {
    method.docs.iter().find(|(n, _)| n == "side").map(|(_, s)| s.as_str())
}

/// What a completion offers: label, LSP kind, detail and text to insert.
pub type Offer = (String, i32, String, Option<String>);

/// Completion inside a contract, from the text before the cursor.
pub fn offers(before: &str, text: &str, api: Option<&Api>) -> Vec<Offer> {
    let head = before.trim_end_matches(|c: char| c.is_alphanumeric() || c == '_');
    if head.lines().last().unwrap_or("").contains("<<") {
        return Vec::new();
    }
    let keyword = |(name, detail): &(&str, &str), after: &str| (name.to_string(), 14, detail.to_string(), Some(format!("{}{}", name, after)));
    if head.ends_with("Enum.") {
        return api.iter().flat_map(|a| a.enums()).map(|e| (e.name.trim_start_matches("Enum.").to_string(), 13, e.signature.clone(), None)).collect();
    }
    let tokens = split(head, &mut Vec::new());
    let tokens = &tokens[..tokens.len() - 1];
    // The block the cursor is in, and how deep.
    let mut open: Vec<usize> = Vec::new();
    let mut angles = 0i32;
    for (i, t) in tokens.iter().enumerate() {
        match t.text.as_str() {
            "{" => open.push(i),
            "}" => {
                open.pop();
            }
            "<" => angles += 1,
            ">" => angles -= 1,
            _ => {}
        }
        if t.text == "{" || t.text == "}" || t.text == ":" {
            angles = 0;
        }
    }
    let last = tokens.last().map(|t| t.text.as_str()).unwrap_or("");
    let word = |i: usize| tokens.get(i).map(|t| t.text.as_str()).unwrap_or("");
    let Some(&start) = open.first() else {
        let fresh = head.lines().last().unwrap_or("").trim().is_empty() || head.ends_with('\n');
        return if fresh { BLOCKS.iter().map(|b| keyword(b, " ")).collect() } else { Vec::new() };
    };
    let kind = if start >= 2 { word(start - 2) } else { "" };
    let option = if last == ":" { word(tokens.len() - 2) } else { "" };
    if open.len() == 1 && kind != "struct" && last == ":" {
        match option {
            "from" => return ["Client", "Server"].iter().map(|s| (s.to_string(), 20, format!("sent by the {}", s.to_lowercase()), None)).collect(),
            "reliable" => return ["true", "false"].iter().map(|s| (s.to_string(), 14, String::new(), None)).collect(),
            "rate" | "data" => return Vec::new(),
            _ => {}
        }
    }
    if last == ":" || angles > 0 {
        let mut items: Vec<Offer> = TYPES
            .iter()
            .map(|(name, args, detail)| (name.to_string(), 25, detail.to_string(), if *args > 0 { Some(format!("{}<", name)) } else { None }))
            .collect();
        let mut whole = Contract::default();
        let all = split(text, &mut whole.diags);
        for pair in all.windows(2).filter(|p| p[0].starts && (p[0].text == "struct" || p[0].text == "enum")) {
            items.push((pair[1].text.clone(), if pair[0].text == "enum" { 13 } else { 22 }, format!("{} of this contract", pair[0].text), None));
        }
        items.extend(DATA.iter().map(|d| (d.to_string(), 7, "Roblox data type".to_string(), None)));
        if let Some(api) = api {
            items.push(("Enum".into(), 9, "an enum of Roblox: Enum.Material".into(), None));
            items.extend(api.types().filter(|s| is_class(api, s)).map(|s| (s.name.clone(), 7, "Roblox class".to_string(), None)));
        }
        return items;
    }
    if open.len() == 1 && (kind == "event" || kind == "query") {
        // The options written so far, outside `data`.
        let mut depth = 0;
        let mut given = Vec::new();
        for (i, t) in tokens.iter().enumerate().skip(start) {
            match t.text.as_str() {
                "{" => depth += 1,
                "}" => depth -= 1,
                _ if depth == 1 && word(i + 1) == ":" => given.push(t.text.as_str()),
                _ => {}
            }
        }
        return OPTIONS
            .iter()
            .filter(|(n, _)| !given.contains(n))
            .filter(|(n, _)| if kind == "query" { *n != "from" && *n != "reliable" } else { *n != "returns" })
            .map(|o| keyword(o, ": "))
            .collect();
    }
    Vec::new()
}

/// `Remotes.BuyItem`: the def with the methods of a message of a contract.
pub fn message_methods<'a>(linked: &'a FileIndex, message: &str) -> Option<&'a Sym> {
    linked.find(&holder(message)).filter(|_| is_contract(&linked.path))
}

/// The canonical type of `Remotes.BuyItem` used as a value.
pub fn value_type(linked: &FileIndex, message: &str) -> Option<String> {
    message_methods(linked, message).map(|s| format!("{}@{}", s.name, crate::types::path_key(&linked.path)))
}

/// `!server` or `!client` at the top of a file.
pub fn side_of_file(text: &str) -> &'static str {
    for line in text.lines().map(str::trim).take_while(|l| l.is_empty() || l.starts_with("<<") || l.starts_with("!as ") || roblox::is_directive(l)) {
        match line {
            "!server" => return "server",
            "!client" => return "client",
            _ => {}
        }
    }
    ""
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{analyze, resolve};
    use crate::json::{self, Json};
    use std::path::PathBuf;

    const API: &str = "class Object <<<ROOT>>> NotCreatable
class Instance Object NotCreatable
p Name string
class Part Instance
class Player Instance NotCreatable
enum Material Plastic Neon
type Vector3
n
r X float
type Ray
r Unit Vector3
type RBXScriptConnection
m Disconnect void
";

    const CONTRACT: &str = "enum Slot { Head, Body }
struct Item {
    id: u16 << the item
    tags: array<string(1..20)>(0..8)
}
event BuyItem {
    from: Client
    rate: 10
    data: { item: string(1..40), slot: optional<Slot> }
}
event Notice { from: Server, reliable: false, data: { text: string, near: Part, look: Enum.Material } }
event Ready { from: Client }
query Price { data: { item: string }, returns: optional<Item> }
";

    /// A Cluaupp project with the contract above.
    struct Game(PathBuf);

    impl Game {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("clpp-flare-{}-{}", name, std::process::id()));
            std::fs::create_dir_all(root.join(".cluaupp")).unwrap();
            std::fs::write(root.join("cluaupp.toml"), "name = \"t\"\n").unwrap();
            std::fs::write(root.join(".cluaupp/roblox.api"), API).unwrap();
            std::fs::write(root.join("Remotes.flare"), CONTRACT).unwrap();
            Game(root)
        }

        fn problems(&self, file: &str, text: &str) -> Vec<String> {
            let a = analyze(&self.0.join(file), text, &|p: &Path| std::fs::read_to_string(p).ok());
            a.diags.iter().filter(|d| d.severity == Severity::Error).map(|d| format!("{}: {}", d.line, d.message)).collect()
        }

        /// Labels offered at the end of `text`.
        fn offered(&self, file: &str, text: &str) -> Vec<String> {
            let mut server = crate::lsp::Server::new();
            let uri = crate::lsp::path_to_uri(&self.0.join(file));
            let send = |server: &mut crate::lsp::Server, method: &str, params: String| {
                server.handle(&json::parse(&format!("{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"{}\",\"params\":{}}}", method, params)).unwrap()).0
            };
            let doc = Json::obj(vec![("uri", Json::str(uri.clone())), ("text", Json::str(text))]);
            send(&mut server, "textDocument/didOpen", format!("{{\"textDocument\":{}}}", doc.to_text()));
            let (line, col) = (text.matches('\n').count(), text.rsplit('\n').next().unwrap().chars().count());
            let out = send(&mut server, "textDocument/completion", format!("{{\"textDocument\":{},\"position\":{{\"line\":{},\"character\":{}}}}}", doc.to_text(), line, col));
            let Json::Arr(items) = out[0].get("result") else { return Vec::new() };
            items.iter().map(|i| i.get("label").as_str().unwrap_or("").to_string()).collect()
        }
    }

    impl Drop for Game {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const SERVER: &str = "!server
link \"./Remotes.flare\" as Remotes

Remotes.BuyItem.Connect(func(Player player, Remotes.BuyItem order) {
    post(player.Name .: order.item)
})
Remotes.Ready.Connect(func() { post(\"ready\") })
Remotes.Price.On(func(Player player, Remotes.Price ask) -> optional<Remotes.Item> {
    return Remotes.Item { id = 1, tags = { \"a\" } }
})
";

    #[test]
    fn a_luau_module_is_linked_without_being_read() {
        let game = Game::new("luau");
        std::fs::write(game.0.join("Fusion.luau"), "local M = {}\nfunction M.scoped() end\nreturn M\n").unwrap();
        std::fs::create_dir_all(game.0.join("React")).unwrap();
        std::fs::write(game.0.join("React/init.lua"), "return {}\n").unwrap();
        let text = "link \"./Fusion.luau\" as Fusion
link \"./React\" as React
auto scope = Fusion.scoped(1)
scope.New(\"Frame\")
React.createElement(\"Frame\")
try {
    scope.New(1)
} catch (any e) {
    post(e)
}
";
        assert_eq!(game.problems("Client.clp", text), Vec::<String>::new());
        assert_eq!(game.problems("Client.clp", "link \"./No.luau\" as No\n").len(), 1);
        assert_eq!(game.problems("Client.clp", "link \"./Nothing\" as No\n").len(), 1);
    }

    #[test]
    fn both_sides_of_a_contract_have_no_errors() {
        let game = Game::new("good");
        assert_eq!(game.problems("Remotes.flare", CONTRACT), Vec::<String>::new());
        assert_eq!(game.problems("Server.clp", SERVER), Vec::<String>::new());
        let client = "!client
link \"./Remotes.flare\" as Remotes
Remotes.BuyItem.Fire(Remotes.BuyItem { item = \"a\", slot = Remotes.Slot::Head })
optional<Remotes.Item> item = Remotes.Price.Invoke(Remotes.Price { item = \"a\" })
RBXScriptConnection c = Remotes.Notice.Connect(func(Remotes.Notice n) { post(n.near.Name) })
c.Disconnect()
";
        assert_eq!(game.problems("Client.clp", client), Vec::<String>::new());
    }

    #[test]
    fn wrong_uses_are_errors() {
        let game = Game::new("uses");
        let text = "!client
link \"./Remotes.flare\" as Remotes
Remotes.BuyItem.Connect(func(Player p, Remotes.BuyItem b) { post(b.item) })
Remotes.BuyItem.Fire(Remotes.Notice { text = \"a\" })
Remotes.BuyItem.Fire()
Remotes.Notice.Connect(func(Player p, Remotes.Notice n) { post(n.text) })
Remotes.Notice.Connect(func(Remotes.BuyItem n) { post(n.item) })
Remotes.BuyItem.Send()
Remotes.Nope.Fire()
number price = Remotes.Price.Invoke(Remotes.Price { item = \"a\" })
Remotes.BuyItem { itm = \"a\" }
";
        let found = game.problems("Client.clp", text);
        for wanted in [
            "3: BuyItem.Connect only works on the server",
            "4: argument 1",
            "5: Fire expects 1 argument(s), got 0",
            "6: this message sends 1 value(s), but the function takes 2",
            "7: value 1 of this message is Notice, but the function takes BuyItem",
            "8: ",
            "9: ",
            "10: ",
            "11: def BuyItem has no field 'itm'",
        ] {
            assert!(found.iter().any(|f| f.starts_with(wanted)), "{} not in {:#?}", wanted, found);
        }
    }

    #[test]
    fn a_broken_contract_says_where() {
        let game = Game::new("broken");
        let text = "event A { data: { x: u8 } }
event B { from: Client, data: { x: u8(0..300), y: int, x: Prt } }
event C { from: Clent }
evento D { from: Client }
event E { from: Server, rate: 5 }
query F { data: { x: u8 } }
struct G { }
struct H { h: H }
event I { from: Client, data: { Fire: u8, d: dictionary<Vector3, u8>, r: Ray } }
event Part { from: Client }
event J { from: Server; }
";
        let found = game.problems("Remotes.flare", text);
        for wanted in [
            "1: A needs 'from: Client' or 'from: Server'",
            "2: u8 goes from 0 to 255: the limit 0..300 does not fit",
            "2: unknown type 'int'",
            "2: unknown type 'Prt'",
            "2: B has the field 'x' twice",
            "3: from is Client or Server, not 'Clent'",
            "4: expected event, query, struct or enum, got 'evento'",
            "5: 'rate' limits what the client sends",
            "6: F needs 'returns: type'",
            "7: G needs at least one field",
            "8: H contains itself",
            "9: a field cannot be called 'Fire'",
            "9: the key of a dictionary",
            "9: a contract cannot send Ray",
            "10: 'Part' is already a name of Roblox",
            "11: unexpected ';'",
        ] {
            assert!(found.iter().any(|f| f.starts_with(wanted)), "{} not in {:#?}", wanted, found);
        }
        // Whoever links a broken contract hears about its first error.
        std::fs::write(game.0.join("Remotes.flare"), text).unwrap();
        let linked = game.problems("Server.clp", "link \"./Remotes.flare\" as Remotes\n");
        assert!(linked[0].starts_with("1: Remotes.flare has an error at 1:"), "{:?}", linked);
    }

    #[test]
    fn completion_knows_the_message_and_the_side() {
        let game = Game::new("complete");
        let head = "link \"./Remotes.flare\" as Remotes\n";
        assert_eq!(game.offered("S.clp", &format!("!server\n{}Remotes.BuyItem.", head)), ["Connect", "Once"]);
        assert_eq!(game.offered("C.clp", &format!("!client\n{}Remotes.BuyItem.", head)), ["Fire"]);
        assert_eq!(game.offered("C.clp", &format!("!client\n{}Remotes.", head)), ["Slot", "Item", "BuyItem", "Notice", "Ready", "Price"]);
        // Not linked yet: offered with the link it needs.
        let loose = game.offered("L.clp", "!client\nRemo");
        assert!(loose.contains(&"Remotes".to_string()) && loose.contains(&"BuyItem".to_string()), "{:?}", loose);

        assert_eq!(game.offered("R.flare", "ev"), ["event", "query", "struct", "enum"]);
        assert_eq!(game.offered("R.flare", "event A {\n    from: Client\n    r"), ["data", "rate", "reliable"]);
        assert_eq!(game.offered("R.flare", "event A { from: "), ["Client", "Server"]);
        let types = game.offered("R.flare", "struct Item { id: u8 }\nevent A { data: { x: array<");
        for t in ["u8", "Item", "Vector3", "Part"] {
            assert!(types.contains(&t.to_string()), "{}", t);
        }
        assert!(!types.contains(&"Ray".to_string()));
        assert_eq!(game.offered("R.flare", "struct A { x: Enum."), ["Material"]);
        assert_eq!(game.offered("R.flare", "struct A { "), Vec::<String>::new());
    }

    #[test]
    fn names_lead_to_the_contract() {
        let game = Game::new("resolve");
        let a = analyze(&game.0.join("Server.clp"), SERVER, &|p: &Path| std::fs::read_to_string(p).ok());
        let at = |name: &str| resolve(&a, a.tokens.iter().position(|t| t.text == name).unwrap()).unwrap();
        assert_eq!(at("BuyItem").pos.line, 6);
        assert!(at("Connect").signature.starts_with("RBXScriptConnection Connect(func<Player, BuyItem, void>"));
        assert_eq!(at("item").signature, "string(1..40) item");
    }
}
