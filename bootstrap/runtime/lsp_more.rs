//! Editor features built on the analysis: find references, rename,
//! signature help, quick fixes (from the checker's "did you mean" and
//! "add the link" advice) and inlay hints with the types of `auto`.

use super::*;

/// A reference: file, 1-based line and column, length in characters.
type Spot = (PathBuf, usize, usize, usize);

/// Where a symbol is declared: name, file and position.
fn decl_key(sym: &Sym, fallback: &Path) -> (String, String, usize, usize) {
    let path = if sym.path.as_os_str().is_empty() { fallback } else { &sym.path };
    (sym.name.clone(), key(path), sym.pos.line, sym.pos.col)
}

/// A name that can be declared: a letter or `_`, then letters, digits, `_`.
fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_alphabetic() || c == '_') && chars.all(|c| c.is_alphanumeric() || c == '_')
}

fn edit(line: usize, col: usize, len: usize, text: &str) -> Json {
    Json::obj(vec![("range", range(line, col, len)), ("newText", Json::str(text))])
}

/// `{ "changes": { uri: [edits] } }`
fn workspace_edit(by_file: Vec<(String, Vec<Json>)>) -> Json {
    Json::obj(vec![("changes", Json::Obj(by_file.into_iter().map(|(uri, edits)| (uri, Json::Arr(edits))).collect()))])
}

/// The parameters inside the last `( ... )` of a signature, with their
/// character offsets: `number Clamp(number v, number lo)` -> [(13, 21), ...].
fn parameter_spans(signature: &str) -> Vec<(usize, usize)> {
    let chars: Vec<char> = signature.chars().collect();
    let Some(close) = chars.iter().rposition(|c| *c == ')') else { return Vec::new() };
    let mut depth = 0;
    let mut open = None;
    for i in (0..close).rev() {
        match chars[i] {
            ')' => depth += 1,
            '(' if depth == 0 => {
                open = Some(i);
                break;
            }
            '(' => depth -= 1,
            _ => {}
        }
    }
    let Some(open) = open else { return Vec::new() };
    let mut spans = Vec::new();
    let mut start = open + 1;
    let mut level = 0;
    for i in open + 1..=close {
        let c = chars[i];
        match c {
            '<' | '(' | '[' => level += 1,
            '>' | ')' | '[' if i < close => level -= 1,
            _ => {}
        }
        if (c == ',' && level == 0) || i == close {
            let (mut s, mut e) = (start, i);
            while s < e && chars[s] == ' ' {
                s += 1;
            }
            while e > s && chars[e - 1] == ' ' {
                e -= 1;
            }
            if e > s {
                spans.push((s, e));
            }
            start = i + 1;
        }
    }
    spans
}

/// The innermost call still open at the end of `text`: the text before its
/// `(` and how many commas came after it (the active parameter). Strings
/// and `<<` comments are skipped.
fn open_call(text: &str) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let mut stack: Vec<(usize, usize)> = Vec::new(); // (position of '(', commas)
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '"' | '`' => {
                i += 1;
                while i < chars.len() && chars[i] != c {
                    if chars[i] == '\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            '<' if i + 1 < chars.len() && chars[i + 1] == '<' => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '(' | '[' | '{' => stack.push((i, 0)),
            ')' | ']' | '}' => {
                stack.pop();
            }
            ',' => {
                if let Some(top) = stack.last_mut() {
                    top.1 += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    let (open, commas) = *stack.last()?;
    if chars[open] != '(' {
        return None;
    }
    Some((chars[..open].iter().collect(), commas))
}

impl Server {
    fn text_of(&self, path: &Path) -> Option<String> {
        self.load(path)
    }

    fn analyze_path(&self, path: &Path) -> Option<Analysis> {
        let text = self.text_of(path)?;
        let loader = |p: &Path| self.load(p);
        let a = analysis::analyze(path, &text, &loader);
        a.index.as_ref()?;
        Some(a)
    }

    /// Every place that names the same declaration as the token under the
    /// cursor: this file, open documents and the project's files.
    fn reference_spots(&self, uri: &str, line: usize, col: usize) -> Option<(Sym, Vec<Spot>)> {
        let a = self.usable(uri)?;
        let i = analysis::token_at(&a.tokens, line, col)?;
        if a.tokens[i].kind != Tk::Ident {
            return None;
        }
        let target = analysis::resolve(&a, i)?;
        if target.kind == SymKind::Builtin || target.path.to_string_lossy().starts_with('@') {
            return None;
        }
        let wanted = decl_key(&target, &a.path);
        let local = matches!(target.kind, SymKind::Local | SymKind::Param);

        let mut files: Vec<PathBuf> = vec![a.path.clone()];
        if !local {
            let decl_file = if target.path.as_os_str().is_empty() { a.path.clone() } else { target.path.clone() };
            files.push(decl_file.clone());
            for (_, (doc_uri, _)) in self.docs.iter() {
                files.push(uri_to_path(doc_uri));
            }
            if let Some(dir) = a.path.parent() {
                workspace_files(dir, 0, &mut files);
            }
        }
        let mut seen = std::collections::HashSet::new();
        files.retain(|f| seen.insert(key(f)));

        let mut spots = Vec::new();
        for file in files {
            let Some(text) = self.text_of(&file) else { continue };
            if !text.contains(&target.name) {
                continue;
            }
            let analyzed = if key(&file) == key(&a.path) { Some(a.clone()) } else { self.analyze_path(&file) };
            let Some(fa) = analyzed else { continue };
            for (k, t) in fa.tokens.iter().enumerate() {
                if t.kind != Tk::Ident || t.text != target.name {
                    continue;
                }
                if let Some(s) = analysis::resolve(&fa, k) {
                    if decl_key(&s, &fa.path) == wanted {
                        spots.push((fa.path.clone(), t.line, t.column, t.text.chars().count()));
                    }
                }
            }
        }
        Some((target, spots))
    }

    pub(super) fn references(&self, params: &Json) -> Json {
        let (uri, line, col) = Self::position(params);
        let include_decl = !matches!(params.get("context").get("includeDeclaration"), Json::Bool(false));
        let Some((target, spots)) = self.reference_spots(&uri, line, col) else { return Json::Arr(Vec::new()) };
        let fallback = uri_to_path(&uri);
        let (_, decl_file, decl_line, decl_col) = decl_key(&target, &fallback);
        Json::Arr(
            spots
                .into_iter()
                .filter(|(p, l, c, _)| include_decl || !(key(p) == decl_file && *l == decl_line && *c == decl_col))
                .map(|(p, l, c, n)| Json::obj(vec![("uri", Json::str(path_to_uri(&p))), ("range", range(l, c, n))]))
                .collect(),
        )
    }

    pub(super) fn prepare_rename(&self, params: &Json) -> Json {
        let (uri, line, col) = Self::position(params);
        let Some(a) = self.usable(&uri) else { return Json::Null };
        let Some(i) = analysis::token_at(&a.tokens, line, col) else { return Json::Null };
        let t = &a.tokens[i];
        match analysis::resolve(&a, i) {
            Some(s) if t.kind == Tk::Ident && s.kind != SymKind::Builtin && !s.path.to_string_lossy().starts_with('@') => {
                Json::obj(vec![("range", range(t.line, t.column, t.text.chars().count())), ("placeholder", Json::str(t.text.clone()))])
            }
            _ => Json::Null,
        }
    }

    pub(super) fn rename(&self, params: &Json) -> Json {
        let (uri, line, col) = Self::position(params);
        let new_name = params.get("newName").as_str().unwrap_or("").to_string();
        if !valid_name(&new_name) || analysis::KEYWORDS.contains(&new_name.as_str()) {
            return Json::Null;
        }
        let Some((_, spots)) = self.reference_spots(&uri, line, col) else { return Json::Null };
        let mut by_file: Vec<(String, Vec<Json>)> = Vec::new();
        for (p, l, c, n) in spots {
            let file_uri = path_to_uri(&p);
            match by_file.iter_mut().find(|(u, _)| *u == file_uri) {
                Some((_, edits)) => edits.push(edit(l, c, n, &new_name)),
                None => by_file.push((file_uri, vec![edit(l, c, n, &new_name)])),
            }
        }
        workspace_edit(by_file)
    }

    /// The function being called around the cursor, its signature and the
    /// parameter the cursor is on.
    pub(super) fn signature_help(&self, params: &Json) -> Json {
        let (uri, line, col) = Self::position(params);
        let path = uri_to_path(&uri);
        let Some((_, text)) = self.docs.get(&key(&path)) else { return Json::Null };
        let before: String = {
            let lines: Vec<&str> = text.split('\n').collect();
            let mut out: Vec<String> = lines.iter().take(line - 1).map(|l| l.to_string()).collect();
            out.push(lines.get(line - 1).map(|l| l.chars().take(col - 1).collect()).unwrap_or_default());
            // A call rarely spans more than a few lines.
            let keep = out.len().saturating_sub(6);
            out[keep..].join("\n")
        };
        let Some((callee_text, active)) = open_call(&before) else { return Json::Null };
        let Some(a) = self.for_completion(&uri, line) else { return Json::Null };
        let Some(sym) = self.callee(&a, line, callee_text.trim_end()) else { return Json::Null };
        let label = sym.signature.lines().next().unwrap_or("").to_string();
        let spans = parameter_spans(&label);
        if spans.is_empty() && !label.contains("()") {
            return Json::Null;
        }
        let mut signature = vec![
            ("label", Json::str(label.clone())),
            ("parameters", Json::Arr(spans.iter().map(|(s, e)| Json::obj(vec![("label", Json::Arr(vec![Json::num(*s as f64), Json::num(*e as f64)]))])).collect())),
        ];
        if let Some((_, d)) = sym.docs.iter().find(|(n, _)| n == "desc") {
            signature.push(("documentation", Json::str(d.clone())));
        }
        Json::obj(vec![
            ("signatures", Json::Arr(vec![Json::obj(signature)])),
            ("activeSignature", Json::num(0)),
            ("activeParameter", Json::num(active.min(spans.len().saturating_sub(1)) as f64)),
        ])
    }

    /// The symbol called by the text before `(`: `Clamp`, `@Heal`,
    /// `hero.Heal`, `Math.sqrt`, `Shape::Circle`, `Geo.Shape::Circle`.
    fn callee(&self, a: &Analysis, line: usize, text: &str) -> Option<Sym> {
        let index = a.index.as_ref()?;
        let segments = member_chain(text);
        let last = segments.last()?.clone();
        // Enum variant: the text before the name ends with `::`.
        let head = text.strip_suffix(last.as_str())?;
        if let Some(owner_text) = head.strip_suffix("::") {
            let owner: Vec<&str> = owner_text.rsplit(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).next().unwrap_or("").split('.').collect();
            let e = match owner.as_slice() {
                [alias, name] if index.roblox_enum(alias, name).is_some() => index.roblox_enum(alias, name)?,
                [alias, name] => a.linked.get(*alias)?.find(name)?,
                [name] => index.find(name)?,
                _ => return None,
            };
            return e.children.iter().find(|v| v.name == last).cloned();
        }
        if segments.len() == 1 {
            if let Some(member) = last.strip_prefix('@') {
                let (_, def) = index.enclosing(line);
                return analysis::typed_member(def?, index, &a.linked, &[], member);
            }
            if let Some(s) = index.find(&last).filter(|s| matches!(s.kind, SymKind::Function)) {
                return Some(s.clone());
            }
            if let Some(s) = index.roblox_value(&last).filter(|s| s.kind == SymKind::Function) {
                return Some(s.clone());
            }
            return analysis::BUILTINS.iter().find(|(b, _, _)| *b == last).map(|(b, sig, doc)| Sym {
                name: b.to_string(),
                kind: SymKind::Builtin,
                pos: Default::default(),
                end_line: 0,
                signature: sig.to_string(),
                docs: vec![("desc".into(), doc.to_string())],
                exported: true,
                arity: None,
                ty: None,
                children: Vec::new(),
                params: Vec::new(),
                path: PathBuf::new(),
            });
        }
        let owner = &segments[..segments.len() - 1];
        if let [alias] = owner {
            if let Some(linked) = a.linked.get(alias.as_str()) {
                return linked.find(&last).cloned();
            }
        }
        let (ty, from) = segments_type(a, line, owner)?;
        let ty = analysis::strip_optional(&ty);
        let (ctx, d) = analysis::def_in_context(a, &ty, &from)?;
        let args = crate::types::split_type(&ty).1;
        analysis::typed_member(d, ctx, &a.linked, &args, &last)
    }

    /// Quick fixes for the diagnostics the editor sends back: the "did you
    /// mean" name, the missing `link` of a standard module, CL++ spellings.
    pub(super) fn code_actions(&self, params: &Json) -> Json {
        let uri = params.get("textDocument").get("uri").as_str().unwrap_or("").to_string();
        let Some((_, text)) = self.docs.get(&key(&uri_to_path(&uri))) else { return Json::Arr(Vec::new()) };
        let lines: Vec<&str> = text.split('\n').collect();
        let mut actions = Vec::new();
        let diagnostics = match params.get("context").get("diagnostics") {
            Json::Arr(d) => d.clone(),
            _ => Vec::new(),
        };
        for d in diagnostics {
            let message = d.get("message").as_str().unwrap_or("").to_string();
            let help = message.split("\nhelp: ").nth(1).unwrap_or("").to_string();
            let start = d.get("range").get("start");
            let end = d.get("range").get("end");
            let line = start.get("line").as_usize().unwrap_or(0) + 1;
            let col = start.get("character").as_usize().unwrap_or(0) + 1;
            let end_col = end.get("character").as_usize().unwrap_or(0) + 1;
            let len = end_col.saturating_sub(col);
            let written: String = lines.get(line - 1).map(|l| l.trim_end_matches('\r').chars().skip(col - 1).take(len).collect()).unwrap_or_default();
            let mut fix = |title: String, edits: Vec<Json>| {
                actions.push(Json::obj(vec![
                    ("title", Json::str(title)),
                    ("kind", Json::str("quickfix")),
                    ("diagnostics", Json::Arr(vec![d.clone()])),
                    ("isPreferred", Json::Bool(true)),
                    ("edit", workspace_edit(vec![(uri.clone(), edits)])),
                ]));
            };
            // help: did you mean 'Name'?
            if let Some(rest) = help.strip_prefix("did you mean '") {
                if let Some(suggested) = rest.strip_suffix("'?") {
                    let mut replacement = suggested.to_string();
                    if replacement.contains('.') && !written.contains('.') {
                        replacement = replacement.rsplit('.').next().unwrap_or("").to_string();
                    }
                    if replacement.starts_with('@') && !written.starts_with('@') {
                        replacement.remove(0);
                    }
                    if len > 0 && !replacement.is_empty() && replacement != written {
                        fix(format!("Change to '{}'", replacement), vec![edit(line, col, len, &replacement)]);
                    }
                }
                continue;
            }
            // help: Math is a standard module: add  link @clpp.math as Math  at the top
            if let Some(statement) = help.split("add  ").nth(1).and_then(|r| r.split("  at the top").next()) {
                if statement.starts_with("link ") {
                    let at = link_line(text);
                    fix(format!("Add '{}'", statement), vec![Json::obj(vec![("range", range(at + 1, 1, 0)), ("newText", Json::str(format!("{}\n", statement)))])]);
                }
                continue;
            }
            // Spellings from other languages.
            let replacement = match help.as_str() {
                "CL++ writes null" => Some("null".to_string()),
                "CL++ writes true and false" => Some(written.to_lowercase()),
                _ => None,
            };
            if let Some(r) = replacement.filter(|r| len > 0 && *r != written) {
                fix(format!("Change to '{}'", r), vec![edit(line, col, len, &r)]);
            }
        }
        Json::Arr(actions)
    }

    /// `auto x = ...` and `for (auto x in ...)`: the type the checker worked
    /// out, shown after the name.
    pub(super) fn inlay_hints(&self, params: &Json) -> Json {
        let uri = params.get("textDocument").get("uri").as_str().unwrap_or("").to_string();
        let first = params.get("range").get("start").get("line").as_usize().unwrap_or(0) + 1;
        let last = params.get("range").get("end").get("line").as_usize().unwrap_or(usize::MAX - 1) + 1;
        let Some(a) = self.usable(&uri) else { return Json::Arr(Vec::new()) };
        let mut hints: Vec<(usize, usize, String)> = Vec::new();
        for ((line, col), ty) in &a.inferred {
            if *line < first || *line > last || ty.contains('?') || ty.is_empty() {
                continue;
            }
            let Some(t) = a.tokens.iter().find(|t| t.line == *line && t.column == *col && t.kind == Tk::Ident) else { continue };
            hints.push((*line, col + t.text.chars().count(), ty.clone()));
        }
        hints.sort();
        Json::Arr(
            hints
                .into_iter()
                .map(|(line, col, ty)| {
                    Json::obj(vec![
                        ("position", Json::obj(vec![("line", Json::num((line - 1) as f64)), ("character", Json::num((col - 1) as f64))])),
                        ("label", Json::str(format!(": {}", ty))),
                        ("kind", Json::num(1)),
                        ("paddingLeft", Json::Bool(false)),
                    ])
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(server: &mut Server, path: &Path, text: &str) -> String {
        let uri = path_to_uri(path);
        server.docs.insert(key(path), (uri.clone(), text.to_string()));
        uri
    }

    fn at(uri: &str, line: usize, character: usize) -> Json {
        json::parse(&format!(
            r#"{{"textDocument":{{"uri":{}}},"position":{{"line":{},"character":{}}},"context":{{"includeDeclaration":true}}}}"#,
            Json::str(uri).to_text(),
            line,
            character
        ))
        .unwrap()
    }

    fn probe() -> PathBuf {
        std::env::temp_dir().join(format!("clpp-lsp-more-{}", std::process::id())).join("main.clp")
    }

    const SOURCE: &str = "number Clamp(number value, number low, number high) {
    if (value < low) {
        return low
    }
    return value
}

def Hero {
    number Hp
    void Heal(number amount) {
        @Hp += amount
    }
}

Hero h = Hero { Hp = 1 }
h.Heal(Clamp(5, 0, 10))
auto total = Clamp(1, 2, 3)
for (auto x in { 1, 2 }) {
    post(x)
}
";

    #[test]
    fn references_and_rename_follow_the_declaration() {
        let mut s = Server::new();
        let path = probe();
        let uri = open(&mut s, &path, SOURCE);
        // On `Clamp` in `h.Heal(Clamp(...))` (line 16, 0-based 15).
        let refs = s.references(&at(&uri, 15, 8));
        let Json::Arr(items) = refs else { panic!("no array") };
        assert_eq!(items.len(), 3, "declaration and two calls: {:?}", items);
        // A parameter: only inside its function.
        let Json::Arr(items) = s.references(&at(&uri, 1, 9)) else { panic!() };
        assert_eq!(items.len(), 3, "value: param, condition, return");
        // Rename the field Hp: declaration, @Hp and the initializer.
        let edit = s.rename(&json::parse(&format!(
            r#"{{"textDocument":{{"uri":{}}},"position":{{"line":8,"character":12}},"newName":"Health"}}"#,
            Json::str(uri.as_str()).to_text()
        )).unwrap());
        let changes = edit.get("changes").get(&uri);
        let Json::Arr(edits) = changes else { panic!("no edits: {:?}", edit) };
        assert_eq!(edits.len(), 3, "{:?}", edits);
        // Keywords are not names.
        let bad = s.rename(&json::parse(&format!(
            r#"{{"textDocument":{{"uri":{}}},"position":{{"line":8,"character":12}},"newName":"while"}}"#,
            Json::str(uri.as_str()).to_text()
        )).unwrap());
        assert!(matches!(bad, Json::Null));
    }

    #[test]
    fn signature_help_marks_the_active_parameter() {
        let mut s = Server::new();
        let path = probe();
        let text = format!("{}post(Clamp(1, |\n", SOURCE);
        let cursor_line = text.lines().position(|l| l.contains('|')).unwrap();
        let character = text.lines().nth(cursor_line).unwrap().find('|').unwrap();
        let uri = open(&mut s, &path, &text.replace('|', ""));
        let help = s.signature_help(&at(&uri, cursor_line, character));
        assert_eq!(help.get("signatures").at(0).get("label").as_str(), Some("number Clamp(number value, number low, number high)"));
        assert_eq!(help.get("activeParameter").as_usize(), Some(1));
        // A method through a variable.
        let text = format!("{}h.Heal(|\n", SOURCE);
        let cursor_line = text.lines().position(|l| l.contains('|')).unwrap();
        let character = text.lines().nth(cursor_line).unwrap().find('|').unwrap();
        let uri = open(&mut s, &path, &text.replace('|', ""));
        let help = s.signature_help(&at(&uri, cursor_line, character));
        assert_eq!(help.get("signatures").at(0).get("label").as_str(), Some("void Hero.Heal(number amount)"));
        assert_eq!(parameter_spans("number Clamp(number value, number low)"), vec![(13, 25), (27, 37)]);
    }

    #[test]
    fn inlay_hints_show_inferred_types() {
        let mut s = Server::new();
        let uri = open(&mut s, &probe(), SOURCE);
        let hints = s.inlay_hints(&json::parse(&format!(
            r#"{{"textDocument":{{"uri":{}}},"range":{{"start":{{"line":0,"character":0}},"end":{{"line":100,"character":0}}}}}}"#,
            Json::str(uri.as_str()).to_text()
        )).unwrap());
        let Json::Arr(items) = hints else { panic!() };
        let labels: Vec<&str> = items.iter().filter_map(|h| h.get("label").as_str()).collect();
        assert!(labels.contains(&": number"), "{:?}", labels);
        assert_eq!(items.len(), 2, "auto total and auto x: {:?}", labels);
    }

    #[test]
    fn quick_fixes_from_the_advice() {
        let mut s = Server::new();
        let text = "number health = 3\npost(helth)\npost(Math.pi)\nauto v = nil\n";
        let uri = open(&mut s, &probe(), text);
        let diags = s.diagnostics(&uri).get("params").get("diagnostics").clone();
        let params = Json::obj(vec![
            ("textDocument", Json::obj(vec![("uri", Json::str(uri.as_str()))])),
            ("context", Json::obj(vec![("diagnostics", diags)])),
        ]);
        let Json::Arr(actions) = s.code_actions(&params) else { panic!() };
        let titles: Vec<&str> = actions.iter().filter_map(|a| a.get("title").as_str()).collect();
        assert!(titles.contains(&"Change to 'health'"), "{:?}", titles);
        assert!(titles.contains(&"Add 'link @clpp.math as Math'"), "{:?}", titles);
        assert!(titles.contains(&"Change to 'null'"), "{:?}", titles);
    }
}
