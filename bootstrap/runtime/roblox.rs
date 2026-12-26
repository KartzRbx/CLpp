//! Roblox classes for the checker and the editor, in Cluaupp projects.
//!
//! A file below a folder with a `cluaupp.toml` sees the Roblox API as if it
//! were one more CL++ file: each class is a def that inherits from its base,
//! each data type a def, each enum an enum class called `Enum.Material`.
//! Inheritance, member checks, hover and completion then work as for any def.
//! The list comes from the `.api` index that Cluaupp writes.

use crate::analysis::{FileIndex, Sym, SymKind};
use crate::ast::Pos;
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

/// The pseudo file that declares the API; canonical types end in `@@roblox`.
pub const FILE: &str = "@roblox";
const MARK: &str = "@@roblox";
const LINK: &str = "@roblox.";

pub struct Api {
    /// Classes, data types, event types and enums.
    pub index: FileIndex,
    /// Names that are values: `Workspace`, `Game`, `Script`, `Vector3`.
    values: HashMap<String, Sym>,
    names: HashMap<String, usize>,
    /// What `link @roblox.X` accepts, with the canonical type of the alias.
    links: Vec<(String, String)>,
}

/// What the folder of a file says about Roblox.
pub enum Project {
    /// Plain CL++.
    None,
    /// A Cluaupp project whose list of classes was not found.
    Missing,
    Loaded(Arc<Api>),
}

type Stamp = Vec<(PathBuf, SystemTime, u64)>;

/// The project a file belongs to. The index is read once and again only when
/// its files change.
pub fn project_of(path: &Path) -> Project {
    let Some(root) = path.ancestors().skip(1).find(|d| d.join("cluaupp.toml").is_file()) else { return Project::None };
    let local = vec![root.join(".cluaupp").join("roblox.api")];
    let home = std::env::var_os("CLUAUPP_HOME").map(PathBuf::from).map(|h| vec![h.join("api/dump/roblox.api"), h.join("api/overrides/types.api")]);
    for files in std::iter::once(local).chain(home) {
        let stamp: Option<Stamp> = files
            .iter()
            .map(|f| std::fs::metadata(f).ok().and_then(|m| Some((f.clone(), m.modified().ok()?, m.len()))))
            .collect();
        let Some(stamp) = stamp else { continue };
        static CACHE: OnceLock<Mutex<Vec<(Stamp, Arc<Api>)>>> = OnceLock::new();
        let mut cache = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, api)) = cache.iter().find(|(s, _)| *s == stamp) {
            return Project::Loaded(api.clone());
        }
        let text: Option<Vec<String>> = files.iter().map(|f| std::fs::read_to_string(f).ok()).collect();
        let Some(text) = text else { continue };
        let api = Arc::new(Api::parse(&text.join("\n")));
        if api.index.symbols.is_empty() {
            continue;
        }
        cache.retain(|(s, _)| s[0].0 != stamp[0].0);
        cache.push((stamp, api.clone()));
        return Project::Loaded(api);
    }
    Project::Missing
}

pub fn is_directive(line: &str) -> bool {
    matches!(line.trim(), "!server" | "!client" | "!module" | "!native")
}

/// `!server` and the other Cluaupp directives at the top of a file are not
/// CL++: they become blanks, so every other token keeps its place.
pub fn without_directives(text: &str) -> Cow<'_, str> {
    let mut found: Vec<usize> = Vec::new();
    let mut in_block = false;
    for (i, raw) in text.split('\n').enumerate() {
        let line = raw.trim();
        let closes = line.contains("]>>") || line.contains("}>>");
        if in_block {
            in_block = !closes;
        } else if line.starts_with("<<[") || line.starts_with("<<{") {
            in_block = !closes;
        } else if is_directive(line) {
            found.push(i);
        } else if !line.is_empty() && !line.starts_with("<<") && !line.starts_with("!as ") {
            break;
        }
    }
    if found.is_empty() {
        return Cow::Borrowed(text);
    }
    let lines: Vec<String> = text
        .split('\n')
        .enumerate()
        .map(|(i, l)| if found.contains(&i) { " ".repeat(l.chars().count()) } else { l.to_string() })
        .collect();
    Cow::Owned(lines.join("\n"))
}

/// `@roblox.Players` -> `Players`.
pub fn link_name(target: &str) -> Option<&str> {
    target.strip_prefix(LINK)
}

/// The type a `link @roblox.X` alias has.
pub fn link_type(name: &str) -> String {
    format!("{}{}", name, MARK)
}

/// `Players` for `@roblox.Players`, `Task` for the library `task`.
pub fn default_alias(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
}

/// The name in a canonical Roblox type: `Part@@roblox` -> `Part`.
pub fn type_name(canonical: &str) -> Option<&str> {
    canonical.strip_suffix(MARK).filter(|n| !n.contains('<'))
}

/// A property that scripts can only read, as its signature says.
pub fn is_read_only(member: &Sym) -> bool {
    member.path == Path::new(FILE) && (member.signature.starts_with("const ") || is_event(member))
}

pub fn is_event(member: &Sym) -> bool {
    member.ty.as_deref().and_then(type_name).map(|t| t.starts_with("event(")).unwrap_or(false)
}

/// `Vector3(1, 2, 3)`: the types that are created by a call.
pub fn has_constructor(def: &Sym) -> bool {
    def.path == Path::new(FILE) && def.children.iter().any(|c| c.name == "__new")
}

pub fn is_abstract(def: &Sym) -> bool {
    def.path == Path::new(FILE) && def.signature.starts_with("abstract ")
}

fn operator_name(op: &str) -> &'static str {
    match op {
        "+" => "__add",
        "-" => "__sub",
        "*" => "__mul",
        "/" => "__div",
        _ => "__neg",
    }
}

fn sym(name: &str, kind: SymKind, signature: String, ty: Option<String>) -> Sym {
    Sym {
        name: name.to_string(),
        kind,
        pos: Pos::default(),
        end_line: 0,
        signature,
        docs: Vec::new(),
        exported: true,
        arity: None,
        ty,
        children: Vec::new(),
        params: Vec::new(),
        path: PathBuf::from(FILE),
    }
}

/// `optional<Instance>` -> `optional<Instance@@roblox>`: only names the index
/// has; the others are left alone and mean "any".
fn canonical(written: &str, known: &dyn Fn(&str) -> bool) -> String {
    let mut out = String::new();
    let mut word = String::new();
    for c in written.chars().chain(std::iter::once('\0')) {
        if matches!(c, '<' | '>' | ',' | '\0') {
            out.push_str(&word);
            if known(&word) {
                out.push_str(MARK);
            }
            word.clear();
            if c != '\0' {
                out.push(c);
            }
        } else {
            word.push(c);
        }
    }
    out
}

/// The def that stands for an event with these parameters. The name has no
/// `<`, `,` or `.`, which mean something in a type.
fn event_name(params: &[&str]) -> String {
    let shown: Vec<String> = params.iter().map(|p| p.replace("Enum.", "").replace('<', "[").replace('>', "]").replace(',', " ")).collect();
    format!("event({})", shown.join("; "))
}

impl Api {
    pub fn parse(text: &str) -> Api {
        let lines: Vec<Vec<&str>> = text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>()).filter(|w| w.len() >= 1).collect();
        // Names first: a class may use one that comes later.
        let mut known: std::collections::HashSet<String> = std::collections::HashSet::new();
        for w in lines.iter().filter(|w| w.len() >= 2) {
            match w[0] {
                "class" | "type" | "lib" => {
                    known.insert(w[1].to_string());
                }
                "enum" => {
                    known.insert(format!("Enum.{}", w[1]));
                }
                _ => {}
            }
        }
        let canon = |t: &str| canonical(t, &|w| known.contains(w));
        let mut symbols: Vec<Sym> = Vec::new();
        let mut events: HashMap<String, usize> = HashMap::new();
        let mut event_defs: Vec<Sym> = Vec::new();
        let mut statics: HashMap<String, Vec<Sym>> = HashMap::new();
        let mut links: Vec<(String, String)> = Vec::new();
        let mut libraries: Vec<String> = Vec::new();
        let mut in_library = false;
        for w in &lines {
            if w.len() == 1 {
                if let ("n", Some(last)) = (w[0], symbols.last_mut()) {
                    let made = sym("__new", SymKind::Method, format!("{}(...)", last.name), Some(link_type(&last.name)));
                    last.children.push(made);
                }
                continue;
            }
            let name = w[1];
            match w[0] {
                "class" => {
                    in_library = false;
                    let base = w.get(2).copied().filter(|b| known.contains(*b));
                    let mut signature = if w[2..].contains(&"NotCreatable") { "abstract def ".to_string() } else { "def ".to_string() };
                    signature.push_str(name);
                    if let Some(b) = base {
                        signature.push_str(&format!(":{}", b));
                    }
                    symbols.push(sym(name, SymKind::Def, signature, base.map(String::from)));
                    if w[2..].contains(&"Service") {
                        links.push((name.to_string(), link_type(name)));
                    }
                    continue;
                }
                "type" => {
                    in_library = false;
                    symbols.push(sym(name, SymKind::Def, format!("final def {}", name), None));
                    continue;
                }
                "lib" => {
                    in_library = true;
                    symbols.push(sym(name, SymKind::Def, format!("final def {}", name), None));
                    libraries.push(name.to_string());
                    continue;
                }
                "enum" => {
                    let full = format!("Enum.{}", name);
                    let mut e = sym(&full, SymKind::Enum, format!("enum class {}", full), None);
                    e.children = w[2..].iter().map(|v| sym(v, SymKind::Variant, format!("{}::{}", full, v), Some(link_type(&full)))).collect();
                    symbols.push(e);
                    continue;
                }
                _ => {}
            }
            let Some(owner) = symbols.last().map(|s| s.name.clone()) else { continue };
            let method = |from: usize, ret: &str| {
                let params: Vec<&str> = w.get(from..).unwrap_or(&[]).to_vec();
                let mut m = sym(name, SymKind::Method, format!("{} {}({})", ret, name, params.join(", ")), Some(canon(ret)));
                m.params = params.iter().map(|p| canon(p)).collect();
                m
            };
            let field = |prefix: &str| {
                let ty = w.get(2).copied().unwrap_or("any");
                sym(name, SymKind::Field, format!("{}{} {}", prefix, ty, name), Some(canon(ty)))
            };
            let member = match w[0] {
                "p" | "c" => field(""),
                "r" => field("const "),
                "m" => method(3, w.get(2).copied().unwrap_or("void")),
                "f" if in_library => method(3, w.get(2).copied().unwrap_or("void")),
                "f" => {
                    statics.entry(owner).or_default().push(method(3, w.get(2).copied().unwrap_or("void")));
                    continue;
                }
                "s" => {
                    statics.entry(owner).or_default().push(field("const "));
                    continue;
                }
                "o" => {
                    // `o * float Vector3`, `o neg - Vector3`.
                    let mut m = sym(operator_name(name), SymKind::Method, String::new(), Some(canon(w.get(3).copied().unwrap_or("any"))));
                    m.params = vec![canon(w.get(2).copied().unwrap_or("any"))];
                    m
                }
                "e" => {
                    let params: Vec<&str> = w[2..].to_vec();
                    let event = event_name(&params);
                    events.entry(event.clone()).or_insert_with(|| {
                        let types: Vec<String> = params.iter().map(|p| canon(p)).collect();
                        event_defs.push(Self::event(&event, &params, types, &canon("RBXScriptConnection")));
                        event_defs.len() - 1
                    });
                    sym(name, SymKind::Field, format!("event {}({})", name, params.join(", ")), Some(link_type(&event)))
                }
                _ => continue,
            };
            if let Some(last) = symbols.last_mut() {
                last.children.push(member);
            }
        }
        symbols.extend(event_defs);

        let mut values: HashMap<String, Sym> = HashMap::new();
        for (name, class) in [("Game", "DataModel"), ("Workspace", "Workspace"), ("Script", "Instance")] {
            if known.contains(class) {
                values.insert(name.into(), sym(name, SymKind::Variable, format!("const {} {}", class, name), Some(link_type(class))));
            }
        }
        // `task` and `coroutine` are globals of Luau: `Task`, with no link.
        for name in libraries {
            // The everyday ones are functions of the language, like push and pop.
            for f in symbols.iter().filter(|s| s.name == name && name == "task").flat_map(|s| &s.children) {
                if matches!(f.name.as_str(), "wait" | "spawn" | "delay" | "cancel") {
                    values.insert(f.name.clone(), Sym { kind: SymKind::Function, ..f.clone() });
                }
            }
            let alias = default_alias(&name);
            values.insert(alias.clone(), sym(&alias, SymKind::Variable, format!("the {} library of Luau", name), Some(link_type(&name))));
        }
        // `Vector3` as a value: its static members, in a def of their own.
        let data: Vec<(String, bool)> = symbols.iter().filter(|s| s.signature.starts_with("final def ")).map(|s| (s.name.clone(), has_constructor(s))).collect();
        for (name, callable) in data {
            let members = statics.remove(&name).unwrap_or_default();
            if members.is_empty() && !callable {
                continue;
            }
            let holder = format!("static {}", name);
            let mut def = sym(&holder, SymKind::Def, format!("final def {}", name), None);
            def.children = members;
            symbols.push(def);
            values.insert(name.clone(), sym(&name, SymKind::Variable, format!("def {}", name), Some(link_type(&holder))));
        }
        let names = symbols.iter().enumerate().rev().map(|(i, s)| (s.name.clone(), i)).collect();
        links.sort();
        Api { index: FileIndex { path: PathBuf::from(FILE), symbols, links: Vec::new(), roblox: None, side: "" }, values, names, links }
    }

    /// `event(Player; any)`: Connect, Once, ConnectParallel and Wait.
    fn event(name: &str, written: &[&str], params: Vec<String>, connection: &str) -> Sym {
        let mut def = sym(name, SymKind::Def, format!("final def RBXScriptSignal<{}>", written.join(", ")), None);
        def.params = params.clone();
        for m in ["Connect", "Once", "ConnectParallel"] {
            let mut method = sym(m, SymKind::Method, format!("RBXScriptConnection {}(func({}) handler)", m, written.join(", ")), Some(connection.to_string()));
            method.params = vec!["func".into()];
            def.children.push(method);
        }
        let first = written.first().copied().unwrap_or("void");
        let mut wait = sym("Wait", SymKind::Method, format!("{} Wait()", first), Some(params.first().cloned().unwrap_or_else(|| "void".into())));
        wait.arity = Some(0);
        def.children.push(wait);
        def
    }

    /// A class, data type or enum by name.
    pub fn find(&self, name: &str) -> Option<&Sym> {
        self.names.get(name).map(|i| &self.index.symbols[*i])
    }

    pub fn value(&self, name: &str) -> Option<&Sym> {
        self.values.get(name)
    }

    pub fn values(&self) -> impl Iterator<Item = &Sym> {
        self.values.values()
    }

    /// The names that can be written as a type (or before `{`).
    pub fn types(&self) -> impl Iterator<Item = &Sym> {
        self.index.symbols.iter().filter(|s| s.kind == SymKind::Def && s.name.chars().all(|c| c.is_alphanumeric() || c == '_') && !self.is_library(&s.name))
    }

    pub fn enums(&self) -> impl Iterator<Item = &Sym> {
        self.index.symbols.iter().filter(|s| s.kind == SymKind::Enum)
    }

    pub fn is_library(&self, name: &str) -> bool {
        name.starts_with(|c: char| c.is_lowercase()) && self.links.iter().any(|(n, _)| n == name)
    }

    pub fn links(&self) -> impl Iterator<Item = &str> {
        self.links.iter().map(|(n, _)| n.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{analyze, resolve, Severity};
    use crate::json::{self, Json};

    /// A small index: enough of each kind of line.
    const API: &str = "class Object <<<ROOT>>> NotCreatable
r ClassName string
m IsA bool string
class Instance Object NotCreatable
p Name string
p Parent Instance
m Destroy void
m Clone Instance
m FindFirstChild Instance string optional<bool>
m FindFirstChildOfClass Instance string
m WaitForChild Instance string float
m GetChildren array<Instance>
class BasePart Instance NotCreatable
p Anchored bool
p Position Vector3
p Material Enum.Material
r Mass float
e Touched BasePart
class Part BasePart
class Model Instance
class Humanoid Instance
p Health float
class Player Instance NotCreatable
p Character Model
e CharacterAdded Model
class Players Instance NotCreatable Service
p MaxPlayers number
m GetPlayers array<Instance>
e PlayerAdded Player
class Workspace Instance NotCreatable Service
p Gravity float
class DataModel Instance NotCreatable
class RemoteEvent Instance
m FireClient void Player any
e OnServerEvent Player any
enum Material Plastic Neon
enum Font Arial
type Vector3
n
r X float
s zero Vector3
o + Vector3 Vector3
o * float Vector3
o neg - Vector3
type RBXScriptConnection
m Disconnect void
type thread
lib task
f wait float optional<float>
f spawn thread any any
f delay thread float any any
f cancel void thread
";

    /// A folder with a Cluaupp project; each test uses its own.
    fn project(name: &str, api: Option<&str>) -> PathBuf {
        let root = std::env::temp_dir().join(format!("clpp-roblox-{}-{}", name, std::process::id()));
        std::fs::create_dir_all(root.join(".cluaupp")).unwrap();
        std::fs::write(root.join("cluaupp.toml"), "name = \"t\"\n").unwrap();
        if let Some(text) = api {
            std::fs::write(root.join(".cluaupp/roblox.api"), text).unwrap();
        }
        root
    }

    fn problems(name: &str, text: &str) -> Vec<String> {
        let root = project(name, Some(API));
        let a = analyze(&root.join("Main.clp"), text, &|p: &Path| std::fs::read_to_string(p).ok());
        std::fs::remove_dir_all(&root).unwrap();
        a.diags.iter().filter(|d| d.severity == Severity::Error).map(|d| format!("{}: {}", d.line, d.message)).collect()
    }

    fn clean(name: &str, text: &str) {
        assert_eq!(problems(name, text), Vec::<String>::new());
    }

    #[test]
    fn a_script_that_uses_the_api_has_no_errors() {
        clean("good", "!server
link @roblox.Players as Players

Part door = Part { Name = \"Door\", Parent = Workspace, Anchored = true, Material = Enum.Material::Neon }
Vector3 up = Vector3(0, 1, 0) * 3 + Vector3.zero
door.Position = -(2 * up)
Workspace.Gravity = 50.0
Humanoid hum = door.WaitForChild(\"Humanoid\")
hum.Health -= 10
optional<Humanoid> late = door.WaitForChild(\"Humanoid\", 5)
Part copy = door.Clone()
if (door != copy.Parent and copy == door) {
    post(\"same\")
}
void OnCharacter(Model character) {
    optional<Humanoid> found = character.FindFirstChildOfClass(\"Humanoid\")
    guard (found) else {
        return
    }
    found.Health = 100
}
Players.PlayerAdded.Connect(func(Player player) {
    player.CharacterAdded.Connect(OnCharacter)
})
Players.PlayerAdded.Once(func() -> void {
    post(\"one\")
})
RemoteEvent remote = RemoteEvent { Name = \"R\" }
remote.OnServerEvent.Connect(func(Player who, string what, number many) {
    remote.FireClient(who, what, many, 1)
})
for (Player p in Players.GetPlayers()) {
    post(p.Name)
}
array<Player> all = Players.GetPlayers()
for (Instance child in Workspace.GetChildren()) {
    if (child:is<Part>) {
        child.Anchored = true
    }
}
RBXScriptConnection link1 = door.Touched.Connect(func(BasePart hit) -> void {
    Task.wait(1.5)
    hit.Destroy()
})
link1.Disconnect()
BasePart first = door.Touched.Wait()
string Shine(BasePart part) {
    match (part.Material) {
        Enum.Material::Neon => return first.Name
        _ => return \"\"
    }
}
post(Shine(door))
");
    }

    #[test]
    fn an_instance_takes_children_and_events() {
        clean("tree", "Part door = Part { Name = \"Door\", Parent = Workspace, Children = {
    Model { Name = \"Handle\", Children = Part { } },
    Part { Touched = func(BasePart hit) { post(hit.Name) } }
} }
post(door.Name)
");
        assert_eq!(problems("tree2", "Part p = Part { Children = { Part { Nome = \"x\" } } }\n"), ["1: def Part has no field 'Nome'"]);
    }

    #[test]
    fn mistakes_are_reported_where_they_are() {
        let found = problems("bad", "link @roblox.Playerz as P
Part a = Part { Nome = \"x\", Touched = 3 }
a.Anchorred = true
a.Mass = 3.0
BasePart b = BasePart { }
Vector3 v = Vector3.zero + 5
Enum.Materal m = null
a.Material = Enum.Material::Neom
a.Material = Enum.Font::Arial
post(Part)
auto h = a.FindFirstChildOfClass(\"Humanoide\")
Humanoid g = a.FindFirstChild(\"Humanoid\")
a.Touched.Connect(func(Player p) { post(p.Name) })
a.Touched.Connect(func(BasePart p, number n) { post(n) })
a.Destroy(1)
post(Workspace.Door)
Prt c = null
");
        for want in [
            "1: Roblox has no service called 'Playerz'",
            "2: def Part has no field 'Nome'",
            "2: Part.Touched cannot be changed",
            "3: Part has no member 'Anchorred'",
            "4: Part.Mass cannot be changed",
            "5: BasePart cannot be created: Roblox does not let scripts make one",
            "6: cannot use '+' with Vector3 and number",
            "7: Roblox has no enum called 'Materal'",
            "8: enum class Enum.Material has no member 'Neom'",
            "9: assignment: expected Enum.Material, got Enum.Font",
            "10: 'Part' is a Roblox class, not a value",
            "11: Roblox has no class called 'Humanoide'",
            "12: 'g': expected Humanoid, got optional<Humanoid>",
            "13: value 1 of this event is BasePart, but the function takes Player",
            "14: this event sends 1 value(s), but the function takes 2",
            "15: Destroy takes at most 0 argument(s), got 1",
            "16: Workspace has no member 'Door'",
            "17: unknown type 'Prt'",
        ] {
            assert!(found.iter().any(|f| f == want), "missing \"{}\" in {:#?}", want, found);
        }
        assert_eq!(found.len(), 18, "{:#?}", found);
    }

    #[test]
    fn the_names_of_the_file_come_first() {
        clean("own", "def Part {\n    number Price\n}\nPart p = Part { Price = 3 }\npost(p.Price)\n");
    }

    #[test]
    fn plain_projects_do_not_see_roblox() {
        let path = std::env::temp_dir().join("clpp-roblox-none").join("Main.clp");
        let a = analyze(&path, "Part p = Part { }\n", &|_: &Path| None);
        assert!(a.diags.iter().any(|d| d.message == "unknown type 'Part'"), "{:?}", a.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    }

    #[test]
    fn without_the_index_only_syntax_is_checked() {
        if std::env::var_os("CLUAUPP_HOME").is_some() {
            return;
        }
        let root = project("missing", None);
        let a = analyze(&root.join("Main.clp"), "Part p = Part { }\n", &|_: &Path| None);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(a.diags.len(), 1);
        assert_eq!(a.diags[0].severity, Severity::Warning);
    }

    #[test]
    fn directives_become_blanks_only_at_the_top() {
        assert_eq!(without_directives("<< nota\n!server\n!as Loja\npost(1)\n!client\n"), "<< nota\n       \n!as Loja\npost(1)\n!client\n");
        assert!(matches!(without_directives("post(1)\n"), Cow::Borrowed(_)));
    }

    #[test]
    fn hover_finds_members_values_and_enums() {
        let root = project("hover", Some(API));
        let text = "link @roblox.Players as Players\nPlayers.PlayerAdded.Connect(func(Player p) { post(p.Name) })\nauto m = Enum.Material::Neon\nauto z = Vector3.zero\nVector3 up = Vector3(1, 2, 3)\n";
        let a = analyze(&root.join("Main.clp"), text, &|_: &Path| None);
        std::fs::remove_dir_all(&root).unwrap();
        let signature = |line: usize, word: &str| {
            let i = a.tokens.iter().position(|t| t.line == line && t.text == word).unwrap();
            resolve(&a, i).map(|s| s.signature).unwrap_or_default()
        };
        assert_eq!(signature(2, "PlayerAdded"), "event PlayerAdded(Player)");
        assert_eq!(signature(2, "Name"), "string Name");
        assert_eq!(signature(3, "Neon"), "Enum.Material::Neon");
        assert_eq!(signature(4, "zero"), "const Vector3 zero");
        assert_eq!(signature(5, "Vector3"), "final def Vector3");
    }

    /// The completion items where `|` is, in a file of a Cluaupp project.
    fn complete(name: &str, marked: &str) -> Vec<Json> {
        let root = project(name, Some(API));
        let uri = crate::lsp::path_to_uri(&root.join("Main.clp"));
        let before = &marked[..marked.find('|').unwrap()];
        let text = marked.replacen('|', "", 1);
        let mut server = crate::lsp::Server::new();
        let open = format!(r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":{},"text":{}}}}}}}"#, Json::str(uri.clone()).to_text(), Json::str(text).to_text());
        server.handle(&json::parse(&open).unwrap());
        let ask = format!(
            r#"{{"jsonrpc":"2.0","id":7,"method":"textDocument/completion","params":{{"textDocument":{{"uri":{}}},"position":{{"line":{},"character":{}}}}}}}"#,
            Json::str(uri).to_text(),
            before.matches('\n').count(),
            before.rsplit('\n').next().unwrap().len()
        );
        let (replies, _) = server.handle(&json::parse(&ask).unwrap());
        std::fs::remove_dir_all(&root).unwrap();
        let reply = replies.into_iter().find(|r| r.get("id").as_usize() == Some(7)).unwrap();
        let mut items = Vec::new();
        while reply.get("result").at(items.len()).get("label").as_str().is_some() {
            items.push(reply.get("result").at(items.len()).clone());
        }
        items
    }

    fn labels(name: &str, marked: &str) -> Vec<String> {
        complete(name, marked).iter().map(|i| i.get("label").as_str().unwrap().to_string()).collect()
    }

    #[test]
    fn completion_offers_members_classes_and_enums() {
        let has = |name: &str, text: &str, want: &[&str], not: &[&str]| {
            let got = labels(name, text);
            for w in want {
                assert!(got.iter().any(|g| g == w), "{}: no {} in {:?}", name, w, got);
            }
            for n in not {
                assert!(!got.iter().any(|g| g == n), "{}: {} should not be in {:?}", name, n, got);
            }
        };
        has("c1", "Part p = Part { }\np.|\n", &["Anchored", "Name", "Touched", "Destroy"], &["Health"]);
        has("c2", "link @roblox.Players as Players\nPlayers.|\n", &["PlayerAdded", "GetPlayers", "MaxPlayers"], &[]);
        has("c3", "Part p = Part { }\np.Material = Enum.Material::|\n", &["Neon", "Plastic"], &["Arial"]);
        has("c4", "auto m = Enum.|\n", &["Material", "Font"], &[]);
        has("c5", "Vector3 v = Vector3.|\n", &["zero"], &["X"]);
        has("c6", "Part p = Part { }\np.Touched.|\n", &["Connect", "Once", "Wait"], &[]);
        has("c7", "Part p = Part { A| }\n", &["Anchored"], &["Mass", "Touched"]);
        has("c8", "hu|\n", &["Humanoid"], &["Part"]);
        has("c9", "wo|\n", &["Workspace"], &[]);
        has("c12", "tas|\n", &["Task"], &[]);
        has("c14", "spa|\n", &["spawn"], &[]);
        has("c13", "Task.|\n", &["wait", "spawn"], &[]);
        has("c10", "Workspace.|\n", &["Gravity"], &[]);
        has("c11", "Part p = Part { }\npost(p.Position.|)\n", &["X"], &["zero"]);
    }

    #[test]
    fn wait_and_spawn_are_functions_of_the_language() {
        clean("bare", "thread late = spawn(func() {\n    wait(1.5)\n    float slept = wait()\n    post(slept)\n})\ncancel(late)\n");
        clean("mine", "void spawn(string name) {\n    post(name)\n}\nspawn(\"Ana\")\n");
        assert_eq!(problems("wrong", "wait(\"a\")\n").len(), 1);
    }

    #[test]
    fn a_library_needs_no_link_and_yields_to_the_file() {
        assert_eq!(problems("lib", "link @roblox.task as Task\nTask.wait(1.0)\n"), ["1: Task is already there without a link"]);
        clean("own-task", "def Task {\n    string Name\n}\nTask t = Task { Name = \"a\" }\npost(t.Name)\n");
    }

    #[test]
    fn a_service_is_offered_with_its_link_below_the_directives() {
        let items = complete("import", "!server\n\npla|\n");
        let players = items.iter().find(|i| i.get("label").as_str() == Some("Players")).expect("Players");
        let edit = players.get("additionalTextEdits").at(0);
        assert_eq!(edit.get("newText").as_str(), Some("link @roblox.Players as Players\n"));
        assert_eq!(edit.get("range").get("start").get("line").as_usize(), Some(1));
        assert_eq!(items.iter().filter(|i| i.get("label").as_str() == Some("Players")).count(), 1);
    }
}
