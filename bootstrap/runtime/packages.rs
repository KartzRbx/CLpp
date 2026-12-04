//! Packages: `clpp.toml`, `clpp-boot install` and `link "pkg:name/file.clp"`.
//!
//! ```toml
//! [package]
//! name = "game"
//! version = "0.1.0"
//!
//! [dependencies.utils]
//! git = "https://github.com/someone/utils.git"
//! rev = "v1.2.0"            # a tag, branch or commit (optional)
//!
//! [dependencies.shared]
//! path = "../shared"        # a folder on this machine
//! ```
//!
//! `clpp-boot install` clones each git dependency into
//! `clpp_packages/<name>/` and writes `clpp_packages/<name>.path` for a
//! path dependency. `link "pkg:utils/text.clp"` then means
//! `clpp_packages/utils/text.clp` next to the nearest `clpp.toml` above the
//! linking file (or the folder in `<name>.path`). The CL++ compiler
//! (src/codegen) and checker (src/checker/linked.clp) follow the same rule.

use crate::stdlib::SVal;
use std::path::{Path, PathBuf};

pub const PREFIX: &str = "pkg:";

/// The folder that holds `clpp.toml`, from `dir` up.
pub fn project_root(dir: &Path) -> Option<PathBuf> {
    let mut at = Some(dir);
    while let Some(d) = at {
        if d.join("clpp.toml").is_file() {
            return Some(d.to_path_buf());
        }
        at = d.parent();
    }
    None
}

/// Where an installed package lives.
fn package_dir(root: &Path, name: &str) -> Option<PathBuf> {
    let packages = root.join("clpp_packages");
    if let Ok(text) = std::fs::read_to_string(packages.join(format!("{}.path", name))) {
        let target = text.trim();
        let path = Path::new(target);
        return Some(if path.is_absolute() { path.to_path_buf() } else { root.join(path) });
    }
    let dir = packages.join(name);
    dir.is_dir().then_some(dir)
}

/// `pkg:utils/text.clp` linked from a file in `dir`: the file, when the
/// package is installed. The error says what to do otherwise.
pub fn resolve(link: &str, dir: &Path) -> Result<PathBuf, String> {
    let rest = link.strip_prefix(PREFIX).ok_or_else(|| format!("'{}' is not a package link", link))?;
    let (name, file) = rest.split_once('/').ok_or_else(|| format!("a package link names the package and a file: pkg:{}/file.clp", rest))?;
    let root = project_root(dir).ok_or_else(|| format!("'{}' needs a clpp.toml: none found from {} up", link, dir.display()))?;
    let base = package_dir(&root, name).ok_or_else(|| format!("package '{}' is not installed: add it to clpp.toml and run clpp-boot install", name))?;
    Ok(crate::analysis::clean_path(&base.join(file)))
}

pub fn is_package_link(link: &str) -> bool {
    link.starts_with(PREFIX)
}

/// The project around `start`: its folder, `[package] name` and the file
/// to build (`entry`, by default `main.clp`).
pub fn project(start: &Path) -> Result<(PathBuf, String, PathBuf), String> {
    let root = project_root(start).ok_or("no clpp.toml here or in a parent folder: give a file (clpp-boot build game.clp) or create a clpp.toml with [package] name")?;
    let manifest = std::fs::read_to_string(root.join("clpp.toml")).map_err(|e| format!("cannot read clpp.toml: {}", e))?;
    let SVal::Map(top) = crate::stdlib::parse_toml(&manifest)? else { return Err("clpp.toml: expected tables".into()) };
    let Some(SVal::Map(package)) = field(&top, "package") else { return Err("clpp.toml needs a [package] table with name = \"...\"".into()) };
    let name = text(package, "name").ok_or("clpp.toml: [package] needs name = \"...\"")?;
    let entry = text(package, "entry").unwrap_or_else(|| "main.clp".to_string());
    Ok((root.clone(), name, root.join(entry)))
}

/// One `[dependencies.<name>]` entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Dependency {
    pub name: String,
    pub git: Option<String>,
    pub rev: Option<String>,
    pub path: Option<String>,
}

fn field<'a>(map: &'a [(SVal, SVal)], key: &str) -> Option<&'a SVal> {
    map.iter().find(|(k, _)| matches!(k, SVal::Str(s) if s == key)).map(|(_, v)| v)
}

fn text(map: &[(SVal, SVal)], key: &str) -> Option<String> {
    match field(map, key) {
        Some(SVal::Str(s)) => Some(s.clone()),
        _ => None,
    }
}

/// The dependencies of a `clpp.toml`.
pub fn dependencies(manifest: &str) -> Result<Vec<Dependency>, String> {
    let SVal::Map(root) = crate::stdlib::parse_toml(manifest)? else { return Err("clpp.toml: expected tables".into()) };
    let mut out = Vec::new();
    if let Some(SVal::Map(deps)) = field(&root, "dependencies") {
        for (key, value) in deps {
            let (SVal::Str(name), SVal::Map(entry)) = (key, value) else {
                return Err("clpp.toml: write each dependency as a table: [dependencies.name]".into());
            };
            let dep = Dependency { name: name.clone(), git: text(entry, "git"), rev: text(entry, "rev"), path: text(entry, "path") };
            if dep.git.is_none() == dep.path.is_none() {
                return Err(format!("clpp.toml: dependency '{}' needs either git = \"url\" or path = \"folder\"", name));
            }
            out.push(dep);
        }
    }
    Ok(out)
}

fn git(args: &[&str], cwd: Option<&Path>) -> Result<String, String> {
    let mut cmd = std::process::Command::new("git");
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let out = cmd.output().map_err(|e| format!("cannot run git: {}", e))?;
    if !out.status.success() {
        return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// `clpp-boot install`: every dependency of the nearest clpp.toml, cloned
/// or linked into clpp_packages/, and clpp.lock with what was installed.
/// Returns one line per dependency.
pub fn install(start: &Path) -> Result<Vec<String>, String> {
    let root = project_root(start).ok_or("no clpp.toml here or in a parent folder: create one with [package] name and version")?;
    let manifest = std::fs::read_to_string(root.join("clpp.toml")).map_err(|e| format!("cannot read clpp.toml: {}", e))?;
    let deps = dependencies(&manifest)?;
    let packages = root.join("clpp_packages");
    std::fs::create_dir_all(&packages).map_err(|e| format!("cannot create clpp_packages: {}", e))?;
    let mut report = Vec::new();
    let mut lock = String::from("# Written by clpp-boot install: what each dependency resolved to.\n");
    for dep in &deps {
        if let Some(path) = &dep.path {
            let target = root.join(path);
            if !target.is_dir() {
                return Err(format!("dependency '{}': folder '{}' not found", dep.name, path));
            }
            std::fs::write(packages.join(format!("{}.path", dep.name)), format!("{}\n", path.replace('\\', "/")))
                .map_err(|e| format!("cannot write {}.path: {}", dep.name, e))?;
            lock.push_str(&format!("{} = path {}\n", dep.name, path.replace('\\', "/")));
            report.push(format!("{}: {} (folder)", dep.name, path));
            continue;
        }
        let url = dep.git.clone().unwrap_or_default();
        let dir = packages.join(&dep.name);
        let _ = std::fs::remove_file(packages.join(format!("{}.path", dep.name)));
        if dir.join(".git").is_dir() {
            git(&["fetch", "--quiet", "--tags", "origin"], Some(&dir))?;
        } else {
            git(&["clone", "--quiet", &url, &dir.to_string_lossy()], None)?;
        }
        if let Some(rev) = &dep.rev {
            git(&["checkout", "--quiet", rev], Some(&dir))?;
        }
        let commit = git(&["rev-parse", "HEAD"], Some(&dir))?;
        lock.push_str(&format!("{} = git {} {}\n", dep.name, url, commit));
        report.push(format!("{}: {} at {}", dep.name, url, &commit[..commit.len().min(12)]));
    }
    std::fs::write(root.join("clpp.lock"), lock).map_err(|e| format!("cannot write clpp.lock: {}", e))?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("clpp-packages-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn project_name_and_entry() {
        let base = temp("project");
        std::fs::create_dir_all(base.join("src")).unwrap();
        std::fs::write(base.join("clpp.toml"), "[package]
name = \"game\"
version = \"0.1.0\"
entry = \"src/start.clp\"
").unwrap();
        let (root, name, entry) = project(&base.join("src")).unwrap();
        assert_eq!(name, "game");
        assert_eq!(root, base);
        assert!(entry.ends_with("start.clp"));
        std::fs::write(base.join("clpp.toml"), "[package]
name = \"game\"
").unwrap();
        assert!(project(&base).unwrap().2.ends_with("main.clp"));
        std::fs::write(base.join("clpp.toml"), "[package]
version = \"1\"
").unwrap();
        assert!(project(&base).unwrap_err().contains("name"));
    }

    #[test]
    fn manifest_dependencies() {
        let deps = dependencies(
            "[package]\nname = \"game\"\nversion = \"0.1.0\"\n\n[dependencies.utils]\ngit = \"https://example.com/utils.git\"\nrev = \"v1\"\n\n[dependencies.shared]\npath = \"../shared\"\n",
        )
        .unwrap();
        assert_eq!(deps.len(), 2);
        assert_eq!(deps[0].git.as_deref(), Some("https://example.com/utils.git"));
        assert_eq!(deps[0].rev.as_deref(), Some("v1"));
        assert_eq!(deps[1].path.as_deref(), Some("../shared"));
        assert!(dependencies("[dependencies.bad]\nrev = \"x\"\n").is_err());
    }

    #[test]
    fn install_path_and_git_dependencies_then_resolve() {
        let base = temp("install");
        // A package in a local git repository, with a tag.
        let repo = base.join("utils-repo");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(repo.join("text.clp"), "export string Shout(string s) {\n    return s .: \"!\"\n}\n").unwrap();
        let ok = |args: &[&str]| git(args, Some(&repo)).unwrap();
        ok(&["init", "--quiet"]);
        ok(&["-c", "user.name=t", "-c", "user.email=t@t", "add", "."]);
        ok(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "--quiet", "-m", "v1"]);
        ok(&["tag", "v1"]);
        // A package in a plain folder.
        std::fs::create_dir_all(base.join("shared")).unwrap();
        std::fs::write(base.join("shared").join("geo.clp"), "export number Twice(number x) {\n    return x * 2\n}\n").unwrap();
        // The project.
        let app = base.join("app");
        std::fs::create_dir_all(app.join("src")).unwrap();
        let url = repo.to_string_lossy().replace('\\', "/");
        std::fs::write(
            app.join("clpp.toml"),
            format!("[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies.utils]\ngit = \"{}\"\nrev = \"v1\"\n\n[dependencies.shared]\npath = \"../shared\"\n", url),
        )
        .unwrap();
        let lines = install(&app.join("src")).unwrap();
        assert_eq!(lines.len(), 2, "{:?}", lines);
        assert!(app.join("clpp_packages").join("utils").join("text.clp").is_file());
        assert!(app.join("clpp.lock").is_file());
        // Links resolve from any folder of the project.
        let text = resolve("pkg:utils/text.clp", &app.join("src")).unwrap();
        assert!(text.ends_with("text.clp") && text.is_file(), "{}", text.display());
        let geo = resolve("pkg:shared/geo.clp", &app.join("src")).unwrap();
        assert!(geo.is_file(), "{}", geo.display());
        assert!(resolve("pkg:missing/x.clp", &app).unwrap_err().contains("not installed"));
        // Installing again keeps working (fetch, checkout).
        assert!(install(&app).is_ok());
    }
}
