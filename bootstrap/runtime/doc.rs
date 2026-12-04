//! `clpp-boot doc <file or folder> [-o out]`: HTML documentation of what
//! each module exports, from its declarations and `<<{ !desc ... }>>` doc
//! comments. One page per file plus an index, in the colors of the site.

use crate::analysis::{self, Sym, SymKind};
use std::path::{Path, PathBuf};

const CSS: &str = "body{margin:0;background:#0D1117;color:#C9D1D9;font:16px/1.6 \"Segoe UI\",Verdana,system-ui,sans-serif}
header{background:#010409;border-bottom:3px solid #1F6FEB;padding:12px 24px;font-weight:700;font-size:20px}
header a{color:#F0F6FC;text-decoration:none}header span{color:#58A6FF}
main{max-width:920px;margin:0 auto;padding:16px 24px 60px}h1,h2,h3{color:#F0F6FC}h2{margin-top:34px;border-bottom:1px solid #2A3340;padding-bottom:4px}
a{color:#58A6FF}.sym{background:#161B22;border:1px solid #2A3340;border-radius:8px;padding:10px 16px;margin:14px 0}
pre{background:#0A0E14;border-left:4px solid #1F6FEB;border-radius:4px;padding:10px 14px;overflow-x:auto;margin:6px 0;font:15px/1.5 Consolas,\"Cascadia Mono\",Menlo,monospace;color:#9CDCFE}
.tag{color:#8B949E;font-size:13px;text-transform:uppercase;letter-spacing:.06em}.member{margin-left:16px}
ul.files li{margin:4px 0}code{color:#58A6FF}";

fn esc(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// `Vec2 __add(Vec2 other)` -> `Vec2 operator +(Vec2 other)`, as written.
fn operators(signature: &str) -> String {
    let mut out = crate::ast::show_typeof(signature);
    for (inner, symbol) in [("__add(", "+("), ("__sub(", "-("), ("__mul(", "*("), ("__div(", "/("), ("__mod(", "%("), ("__eq(", "==("), ("__lt(", "<("), ("__neg(", "-(")] {
        out = out.replace(inner, &format!("operator {}", symbol));
    }
    out
}

/// The doc tags of a symbol: description first, then params, return, example.
fn tags(sym: &Sym) -> String {
    let mut out = String::new();
    for (name, value) in &sym.docs {
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match name.as_str() {
            "desc" => out.push_str(&format!("<p>{}</p>", esc(value))),
            "example" => out.push_str(&format!("<div class=\"tag\">Example</div><pre>{}</pre>", esc(value))),
            "name" => {}
            other => out.push_str(&format!("<p><span class=\"tag\">{}</span> {}</p>", esc(other), esc(value))),
        }
    }
    out
}

fn kind_title(kind: SymKind) -> Option<&'static str> {
    Some(match kind {
        SymKind::Def => "Defs",
        SymKind::Interface => "Interfaces",
        SymKind::Enum => "Enums",
        SymKind::TypeAlias => "Types",
        SymKind::Function => "Functions",
        SymKind::Variable => "Constants and variables",
        _ => return None,
    })
}

/// The page of one module: its exported symbols grouped by kind.
pub fn module_page(title: &str, index: &analysis::FileIndex) -> String {
    let mut body = format!("<h1>{}</h1><p><code>{}</code></p>", esc(title), esc(&index.path.to_string_lossy().replace('\\', "/")));
    let order = [SymKind::Def, SymKind::Interface, SymKind::Enum, SymKind::TypeAlias, SymKind::Function, SymKind::Variable];
    let mut any = false;
    for kind in order {
        let mut syms: Vec<&Sym> = index.symbols.iter().filter(|s| s.exported && s.kind == kind).collect();
        if syms.is_empty() {
            continue;
        }
        any = true;
        syms.sort_by(|a, b| a.name.cmp(&b.name));
        body.push_str(&format!("<h2>{}</h2>", kind_title(kind).unwrap_or("")));
        for s in syms {
            body.push_str(&format!("<div class=\"sym\" id=\"{}\"><h3>{}</h3><pre>{}</pre>{}", esc(&s.name), esc(&s.name), esc(&operators(&s.signature)), tags(s)));
            // Members of a def: public fields and methods, each with its docs.
            if s.kind == SymKind::Def {
                for m in s.children.iter().filter(|m| !analysis::is_private(m)) {
                    body.push_str(&format!("<div class=\"member\"><pre>{}</pre>{}</div>", esc(&operators(m.signature.lines().next().unwrap_or(""))), tags(m)));
                }
            }
            body.push_str("</div>");
        }
    }
    if !any {
        body.push_str("<p>This module exports nothing: mark declarations with <code>export</code> to document them.</p>");
    }
    page(title, &body)
}

fn page(title: &str, body: &str) -> String {
    format!(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
<title>{} - CL++ docs</title><style>{}</style></head><body><header><a href=\"index.html\">CL<span>++</span> docs</a></header><main>{}</main></body></html>\n",
        esc(title),
        CSS,
        body
    )
}

fn collect(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        if path.extension().map(|e| e == "clp").unwrap_or(false) && !path.to_string_lossy().ends_with(".fail.clp") {
            out.push(path.to_path_buf());
        }
        return;
    }
    let Ok(entries) = std::fs::read_dir(path) else { return };
    let mut list: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    list.sort();
    for p in list {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !(name.starts_with('.') || name == "target" || name == "build" || name == "clpp_packages") {
            collect(&p, out);
        }
    }
}

/// Writes the pages; returns how many modules were documented.
pub fn generate(target: &Path, out_dir: &Path) -> Result<usize, String> {
    let mut files = Vec::new();
    collect(target, &mut files);
    if files.is_empty() {
        return Err(format!("no .clp files in {}", target.display()));
    }
    std::fs::create_dir_all(out_dir).map_err(|e| format!("cannot create {}: {}", out_dir.display(), e))?;
    let base = if target.is_file() { target.parent().unwrap_or(Path::new("")).to_path_buf() } else { target.to_path_buf() };
    let mut entries = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {}", file.display(), e))?;
        let a = analysis::analyze(file, &text, &|p: &Path| std::fs::read_to_string(p).ok());
        let Some(index) = a.index else {
            eprintln!("skipped {}: it does not parse", file.display());
            continue;
        };
        let relative = file.strip_prefix(&base).unwrap_or(file).to_string_lossy().replace('\\', "/");
        let title = relative.trim_end_matches(".clp").to_string();
        let page_name = format!("{}.html", title.replace('/', "_"));
        let exported = index.symbols.iter().filter(|s| s.exported).count();
        std::fs::write(out_dir.join(&page_name), module_page(&title, &index)).map_err(|e| format!("cannot write {}: {}", page_name, e))?;
        entries.push((title, page_name, exported));
    }
    let mut list = String::from("<h1>Modules</h1><ul class=\"files\">");
    for (title, page_name, exported) in &entries {
        list.push_str(&format!("<li><a href=\"{}\">{}</a> <span class=\"tag\">{} exported</span></li>", page_name, esc(title), exported));
    }
    list.push_str("</ul>");
    std::fs::write(out_dir.join("index.html"), page("Modules", &list)).map_err(|e| format!("cannot write index.html: {}", e))?;
    Ok(entries.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_exported_symbols_with_their_doc_comments() {
        let dir = std::env::temp_dir().join(format!("clpp-doc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("shop.clp"),
            "<<{\n    !name = \"Price\"\n    !desc = \"What an item costs, with tax.\"\n}>>\nexport number Price(number base) {\n    return base * 2\n}\n\nnumber Hidden() {\n    return 1\n}\n\nexport def Item {\n    string Name\n    number Cost = 1\n}\n",
        )
        .unwrap();
        let out = dir.join("out");
        assert_eq!(generate(&dir, &out).unwrap(), 1);
        let page = std::fs::read_to_string(out.join("shop.html")).unwrap();
        assert!(page.contains("What an item costs, with tax."), "{}", page);
        assert!(page.contains("Price") && page.contains("Item") && page.contains("Name"));
        assert!(!page.contains("Hidden"), "not exported");
        assert!(std::fs::read_to_string(out.join("index.html")).unwrap().contains("shop.html"));
    }
}
