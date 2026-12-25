//! `clpp-boot repl`: type CL++ and see the result right away.
//!
//! Each entry runs in one module that lives for the whole session, so
//! variables, functions, defs and links stay. A bare expression shows its
//! value. Before running, the checker looks at the session plus the new
//! entry and reports the entry's errors (it does not run then).

use crate::interp::{Interp, ReplSession};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

const HELP: &str = "CL++ REPL. Type code and press Enter; an open { or ( continues on the next line.
  1 + 2               shows the value of an expression
  number x = 5        variables, functions, defs and links stay for the session
  :vars               names declared so far
  :reset              forget everything
  :help               this text
  :quit               leave (also Ctrl+Z / Ctrl+D)";

/// Open brackets not closed yet, ignoring text in quotes and `<<` comments.
fn open_brackets(text: &str) -> i32 {
    let chars: Vec<char> = text.chars().collect();
    let mut depth = 0;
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
            '<' if chars.get(i + 1) == Some(&'<') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    depth
}

/// The session: the interpreter state and the text that ran, for the checker.
pub struct Repl {
    interp: Interp,
    session: ReplSession,
    /// Everything that ran, so later entries are checked in context.
    source: String,
    path: PathBuf,
}

impl Repl {
    pub fn new(dir: &Path) -> Repl {
        let path = dir.join("repl.clp");
        let mut interp = Interp::new(Vec::new());
        let session = interp.repl_session(&path);
        Repl { interp, session, source: String::new(), path }
    }

    /// Runs one complete entry; what to show for it (a value, errors), or
    /// None when it printed what it had to print itself.
    pub fn entry(&mut self, text: &str) -> Option<String> {
        let trimmed = text.trim();
        match trimmed {
            "" => return None,
            ":help" | ":h" => return Some(HELP.to_string()),
            ":vars" => {
                let names = self.session.names();
                return Some(if names.is_empty() { "(nothing declared yet)".to_string() } else { names.join("\n") });
            }
            ":reset" => {
                self.session = self.interp.repl_session(&self.path);
                self.source.clear();
                return Some("(session cleared)".to_string());
            }
            _ => {}
        }
        // The checker reads the session plus this entry; only the entry's
        // errors count (earlier lines already ran).
        let before = self.source.lines().count();
        let candidate = format!("{}{}\n", self.source, text);
        let a = crate::analysis::analyze(&self.path, &candidate, &|p: &Path| std::fs::read_to_string(p).ok());
        let errors: Vec<String> = a
            .diags
            .iter()
            .filter(|d| d.severity == crate::analysis::Severity::Error && d.line > before)
            .filter(|d| !d.message.contains("more than once") && !d.message.contains("already declared"))
            .map(|d| {
                let help = d.help.as_ref().map(|h| format!("\n  help: {}", h)).unwrap_or_default();
                format!("error: {}{}", d.message, help)
            })
            .collect();
        if !errors.is_empty() {
            return Some(errors.join("\n"));
        }
        match self.interp.repl_run(&self.session, text, &candidate) {
            Ok(shown) => {
                self.source = candidate;
                shown
            }
            Err(message) => Some(message),
        }
    }

    /// Reads entries until `:quit` or the end of the input.
    pub fn run(&mut self, input: &mut impl BufRead, out: &mut impl Write, prompts: bool) {
        if prompts {
            let _ = writeln!(out, "CL++ {} REPL. :help for help, :quit to leave.", env!("CARGO_PKG_VERSION"));
        }
        let mut pending = String::new();
        loop {
            if prompts {
                let _ = write!(out, "{}", if pending.is_empty() { "clp> " } else { "...  " });
                let _ = out.flush();
            }
            let mut line = String::new();
            match input.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let line = line.trim_end_matches(['\r', '\n']);
            if pending.is_empty() && matches!(line.trim(), ":quit" | ":q" | ":exit" | "exit") {
                break;
            }
            pending.push_str(line);
            pending.push('\n');
            if open_brackets(&pending) > 0 {
                continue;
            }
            let entry = std::mem::take(&mut pending);
            if let Some(shown) = self.entry(&entry) {
                let _ = writeln!(out, "{}", shown);
                let _ = out.flush();
            }
        }
    }
}

pub fn run() -> i32 {
    let dir = std::env::current_dir().unwrap_or_default();
    let mut repl = Repl::new(&dir);
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    repl.run(&mut input, &mut out, true);
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(lines: &str) -> Vec<String> {
        let mut repl = Repl::new(&std::env::temp_dir());
        let mut input = std::io::Cursor::new(lines.as_bytes().to_vec());
        let mut out = Vec::new();
        repl.run(&mut input, &mut out, false);
        String::from_utf8(out).unwrap().lines().map(str::to_string).collect()
    }

    #[test]
    fn values_state_and_errors() {
        let out = session(
            "1 + 2\n\
             number x = 20\n\
             x * 2\n\
             number Twice(number n) {\n    return n * 2\n}\n\
             Twice(x)\n\
             \"hi\" .: \"!\"\n\
             number Twice(number n) {\n    return n * 3\n}\n\
             Twice(1)\n\
             string s = 5\n\
             x\n\
             report(\"boom\")\n\
             x + 1\n\
             :vars\n",
        );
        assert_eq!(out[0], "3");
        assert_eq!(out[1], "40");
        assert_eq!(out[2], "40", "the function stays for the session");
        assert_eq!(out[3], "\"hi!\"");
        assert_eq!(out[4], "3", "a function can be declared again");
        assert!(out[5].starts_with("error: 's': expected string, got number"), "{:?}", out);
        // The checker's help line, then the next entry: x is still 20.
        assert!(out[6].starts_with("  help:"), "{:?}", out);
        assert_eq!(out[7], "20", "an entry with an error does not run");
        assert!(out.iter().any(|l| l.contains("boom")), "{:?}", out);
        assert!(out.iter().any(|l| l == "21"), "a runtime error does not end the session: {:?}", out);
        assert!(out.iter().any(|l| l.contains("Twice")) && out.iter().any(|l| l.contains("x")), "{:?}", out);
    }

    #[test]
    fn defs_links_and_reset() {
        let out = session(
            "link @clpp.math as Math\n\
             Math.sqrt(16.0)\n\
             def Point {\n    number X\n    number Y\n}\n\
             Point p = Point { X = 1, Y = 2 }\n\
             p.X + p.Y\n\
             :reset\n\
             p\n",
        );
        assert_eq!(out[0], "4.0");
        assert_eq!(out[1], "3");
        assert_eq!(out[2], "(session cleared)");
        assert!(out[3].contains("'p' is not defined"), "{:?}", out);
    }

    #[test]
    fn an_empty_literal_takes_the_type_of_an_earlier_entry() {
        let out = session("dictionary<string, bool> d = { x = true }\nd = {}\nfind(d, \"x\")\nauto a = {}\nfind(a, 1)\n");
        assert_eq!(out, ["{}", "false", "-1"]);
    }

    #[test]
    fn brackets_continue_the_entry() {
        assert_eq!(open_brackets("void F() {"), 1);
        assert_eq!(open_brackets("post(\"{\")"), 0);
        assert_eq!(open_brackets("x << {"), 0);
    }
}
