//! `clpp-boot debug`: a debug adapter (Debug Adapter Protocol over stdio)
//! on top of the interpreter. Breakpoints, continue, step over / into /
//! out, the call stack, locals and globals (expandable), and evaluating a
//! name or a path like `hero.Bag.Gold` when paused.
//!
//! The interpreter calls the `Hook` before each statement. While paused,
//! the hook reads the editor's requests itself, so no second thread is
//! needed. Program output goes to the editor as `output` events, because
//! stdout carries the protocol.

use crate::interp::{debug_children, debug_text, debug_type, Interp, Snapshot, Value};
use crate::json::Json;
use crate::lsp::{read_message, write_message};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::Path;
use std::rc::Rc;

/// What the interpreter asks before each statement.
pub trait Hook {
    /// Pause before this statement? `depth` is the number of calls running.
    fn should_pause(&mut self, file: &str, line: usize, depth: usize) -> bool;
    /// Paused: answer the editor until it says to go on. Err stops the program.
    fn paused(&mut self, snapshot: Snapshot) -> Result<(), String>;
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Run,
    /// Stop at the next statement anywhere.
    StepIn,
    /// Stop at the next statement at this depth or above.
    StepOver(usize),
    /// Stop once back in a caller (depth below this one).
    StepOut(usize),
}

/// Files compare without case and with forward slashes.
/// The real path of a file as a comparable key: the editor and the
/// interpreter can name the same file differently (Windows short names like
/// RUNNER~1, macOS /var being /private/var), so both sides are resolved.
/// Resolved once per path; this runs on every line while debugging.
fn norm(path: &str) -> String {
    thread_local! {
        static KEYS: RefCell<std::collections::HashMap<String, String>> = RefCell::new(std::collections::HashMap::new());
    }
    KEYS.with(|keys| {
        if let Some(k) = keys.borrow().get(path) {
            return k.clone();
        }
        let real = std::fs::canonicalize(path).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| path.to_string());
        let key = real.trim_start_matches(r"\\?\").replace('\\', "/").to_lowercase();
        keys.borrow_mut().insert(path.to_string(), key.clone());
        key
    })
}

type Out = Rc<RefCell<Box<dyn Write>>>;

struct Channel {
    input: Box<dyn BufRead>,
    out: Out,
    seq: u64,
}

impl Channel {
    fn send(&mut self, mut pairs: Vec<(&str, Json)>) {
        self.seq += 1;
        pairs.insert(0, ("seq", Json::num(self.seq as f64)));
        write_message(&mut *self.out.borrow_mut(), &Json::obj(pairs));
    }

    fn event(&mut self, name: &str, body: Json) {
        self.send(vec![("type", Json::str("event")), ("event", Json::str(name)), ("body", body)]);
    }

    fn respond(&mut self, request: &Json, body: Json) {
        self.send(vec![
            ("type", Json::str("response")),
            ("request_seq", request.get("seq").clone()),
            ("success", Json::Bool(true)),
            ("command", request.get("command").clone()),
            ("body", body),
        ]);
    }

    fn refuse(&mut self, request: &Json, message: &str) {
        self.send(vec![
            ("type", Json::str("response")),
            ("request_seq", request.get("seq").clone()),
            ("success", Json::Bool(false)),
            ("command", request.get("command").clone()),
            ("message", Json::str(message)),
        ]);
    }
}

/// Breakpoints, stepping and the values shown while paused.
struct Session {
    chan: Channel,
    breakpoints: HashMap<String, Vec<usize>>,
    mode: Mode,
    /// Where the previous statement was: several statements on one line
    /// pause once.
    previous: (usize, String, usize),
    /// Expandable values of this pause: reference = index + 1000.
    values: Vec<Value>,
    snapshot: Option<Snapshot>,
    reason: &'static str,
}

impl Session {
    fn set_breakpoints(&mut self, request: &Json) {
        let path = request.get("arguments").get("source").get("path").as_str().unwrap_or("").to_string();
        let mut lines = Vec::new();
        if let Json::Arr(list) = request.get("arguments").get("breakpoints") {
            for b in list {
                if let Some(l) = b.get("line").as_usize() {
                    lines.push(l);
                }
            }
        }
        let verified: Vec<Json> = lines.iter().map(|l| Json::obj(vec![("verified", Json::Bool(true)), ("line", Json::num(*l as f64))])).collect();
        self.breakpoints.insert(norm(&path), lines);
        self.chan.respond(request, Json::obj(vec![("breakpoints", Json::Arr(verified))]));
    }

    fn variable(&mut self, name: &str, v: &Value) -> Json {
        let children = debug_children(v);
        let reference = if children.is_empty() {
            0
        } else {
            self.values.push(v.clone());
            self.values.len() + 999
        };
        Json::obj(vec![
            ("name", Json::str(name)),
            ("value", Json::str(debug_text(v))),
            ("type", Json::str(debug_type(v))),
            ("variablesReference", Json::num(reference as f64)),
        ])
    }

    /// `hero`, `hero.Bag.Gold`, `items[0]` among the paused values.
    fn lookup(&self, expression: &str) -> Option<Value> {
        let snap = self.snapshot.as_ref()?;
        let mut parts = expression.trim().split('.');
        let first = parts.next()?;
        let (head, index) = match first.split_once('[') {
            Some((h, rest)) => (h, Some(rest.trim_end_matches(']'))),
            None => (first, None),
        };
        let mut value = snap.locals.iter().rev().find(|(n, _)| n == head).or_else(|| snap.globals.iter().find(|(n, _)| n == head)).map(|(_, v)| v.clone())?;
        if let Some(i) = index {
            value = debug_children(&value).into_iter().find(|(n, _)| n == &format!("[{}]", i))?.1;
        }
        for part in parts {
            value = debug_children(&value).into_iter().find(|(n, _)| n == part)?.1;
        }
        Some(value)
    }

    /// One request while paused. Some(Ok) goes on running, Some(Err) stops.
    fn handle_paused(&mut self, request: &Json) -> Option<Result<(), String>> {
        let command = request.get("command").as_str().unwrap_or("").to_string();
        let depth = self.snapshot.as_ref().map(|s| s.stack.len()).unwrap_or(0);
        match command.as_str() {
            "threads" => self.chan.respond(request, Json::obj(vec![("threads", Json::Arr(vec![Json::obj(vec![("id", Json::num(1)), ("name", Json::str("main"))])]))])),
            "stackTrace" => {
                let stack = self.snapshot.as_ref().map(|s| s.stack.clone()).unwrap_or_default();
                let frames: Vec<Json> = stack
                    .iter()
                    .enumerate()
                    .rev()
                    .map(|(i, (name, file, line))| {
                        let short = Path::new(file).file_name().and_then(|n| n.to_str()).unwrap_or(file).to_string();
                        Json::obj(vec![
                            ("id", Json::num(i as f64)),
                            ("name", Json::str(name.clone())),
                            ("source", Json::obj(vec![("name", Json::str(short)), ("path", Json::str(file.clone()))])),
                            ("line", Json::num(*line as f64)),
                            ("column", Json::num(1)),
                        ])
                    })
                    .collect();
                let total = frames.len();
                self.chan.respond(request, Json::obj(vec![("stackFrames", Json::Arr(frames)), ("totalFrames", Json::num(total as f64))]));
            }
            "scopes" => {
                // Values are known for the paused (innermost) frame.
                let frame = request.get("arguments").get("frameId").as_usize().unwrap_or(0);
                let scopes = if frame + 1 == depth || depth == 0 {
                    vec![
                        Json::obj(vec![("name", Json::str("Locals")), ("variablesReference", Json::num(1)), ("expensive", Json::Bool(false))]),
                        Json::obj(vec![("name", Json::str("Globals")), ("variablesReference", Json::num(2)), ("expensive", Json::Bool(false))]),
                    ]
                } else {
                    Vec::new()
                };
                self.chan.respond(request, Json::obj(vec![("scopes", Json::Arr(scopes))]));
            }
            "variables" => {
                let reference = request.get("arguments").get("variablesReference").as_usize().unwrap_or(0);
                let pairs: Vec<(String, Value)> = match reference {
                    1 => self.snapshot.as_ref().map(|s| s.locals.clone()).unwrap_or_default(),
                    2 => self.snapshot.as_ref().map(|s| s.globals.clone()).unwrap_or_default(),
                    r if r >= 1000 => self.values.get(r - 1000).map(debug_children).unwrap_or_default(),
                    _ => Vec::new(),
                };
                let vars: Vec<Json> = pairs.iter().map(|(n, v)| self.variable(n, v)).collect();
                self.chan.respond(request, Json::obj(vec![("variables", Json::Arr(vars))]));
            }
            "evaluate" => {
                let expression = request.get("arguments").get("expression").as_str().unwrap_or("").to_string();
                match self.lookup(&expression) {
                    Some(v) => {
                        let var = self.variable(&expression, &v);
                        self.chan.respond(
                            request,
                            Json::obj(vec![("result", var.get("value").clone()), ("type", var.get("type").clone()), ("variablesReference", var.get("variablesReference").clone())]),
                        );
                    }
                    None => self.chan.refuse(request, "only names and paths like hero.Bag.Gold or items[0] can be shown while paused"),
                }
            }
            "setBreakpoints" => self.set_breakpoints(request),
            "continue" => {
                self.mode = Mode::Run;
                self.chan.respond(request, Json::obj(vec![("allThreadsContinued", Json::Bool(true))]));
                return Some(Ok(()));
            }
            "next" | "stepIn" | "stepOut" => {
                self.mode = match command.as_str() {
                    "next" => Mode::StepOver(depth),
                    "stepIn" => Mode::StepIn,
                    _ => Mode::StepOut(depth),
                };
                self.chan.respond(request, Json::Null);
                return Some(Ok(()));
            }
            "disconnect" | "terminate" => {
                self.chan.respond(request, Json::Null);
                return Some(Err("stopped by the debugger".into()));
            }
            _ => self.chan.respond(request, Json::Null),
        }
        None
    }
}

/// The hook the interpreter holds; the session is shared with the runner.
struct DapHook(Rc<RefCell<Session>>);

impl Hook for DapHook {
    fn should_pause(&mut self, file: &str, line: usize, depth: usize) -> bool {
        let mut s = self.0.borrow_mut();
        let here = (depth, norm(file), line);
        let moved = here != s.previous;
        s.previous = here.clone();
        if !moved {
            return false;
        }
        let breakpoint = s.breakpoints.get(&here.1).map(|l| l.contains(&line)).unwrap_or(false);
        let step = match s.mode {
            Mode::Run => false,
            Mode::StepIn => true,
            Mode::StepOver(d) => depth <= d,
            Mode::StepOut(d) => depth < d,
        };
        if breakpoint || step {
            s.reason = if breakpoint && s.mode == Mode::Run { "breakpoint" } else if s.reason == "entry" { "entry" } else { "step" };
            true
        } else {
            false
        }
    }

    fn paused(&mut self, snapshot: Snapshot) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        s.values.clear();
        s.snapshot = Some(snapshot);
        let reason = s.reason;
        s.chan.event("stopped", Json::obj(vec![("reason", Json::str(reason)), ("threadId", Json::num(1)), ("allThreadsStopped", Json::Bool(true))]));
        s.reason = "step";
        loop {
            let Some(request) = read_message(&mut s.chan.input) else { return Err("the editor closed the debug session".into()) };
            if let Some(outcome) = s.handle_paused(&request) {
                s.snapshot = None;
                return outcome;
            }
        }
    }
}

/// Runs one debug session over the given streams.
pub fn serve(input: Box<dyn BufRead>, output: Box<dyn Write>) -> i32 {
    let out: Out = Rc::new(RefCell::new(output));
    let session = Rc::new(RefCell::new(Session {
        chan: Channel { input, out: out.clone(), seq: 0 },
        breakpoints: HashMap::new(),
        mode: Mode::Run,
        previous: (usize::MAX, String::new(), 0),
        values: Vec::new(),
        snapshot: None,
        reason: "breakpoint",
    }));

    // Until the editor has sent launch and configurationDone.
    let mut program: Option<String> = None;
    let mut args: Vec<String> = Vec::new();
    let mut configured = false;
    while program.is_none() || !configured {
        let Some(request) = read_message(&mut session.borrow_mut().chan.input) else { return 1 };
        let command = request.get("command").as_str().unwrap_or("").to_string();
        let mut s = session.borrow_mut();
        match command.as_str() {
            "initialize" => {
                s.chan.respond(
                    &request,
                    Json::obj(vec![
                        ("supportsConfigurationDoneRequest", Json::Bool(true)),
                        ("supportsEvaluateForHovers", Json::Bool(true)),
                        ("supportsTerminateRequest", Json::Bool(true)),
                    ]),
                );
                s.chan.event("initialized", Json::obj(vec![]));
            }
            "launch" => {
                let a = request.get("arguments");
                program = a.get("program").as_str().map(str::to_string);
                if let Json::Arr(list) = a.get("args") {
                    args = list.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
                }
                if matches!(a.get("stopOnEntry"), Json::Bool(true)) {
                    s.mode = Mode::StepIn;
                    s.reason = "entry";
                }
                if program.is_none() {
                    s.chan.refuse(&request, "launch needs \"program\": the .clp file to debug");
                    return 1;
                }
                s.chan.respond(&request, Json::Null);
            }
            "setBreakpoints" => s.set_breakpoints(&request),
            "configurationDone" => {
                configured = true;
                s.chan.respond(&request, Json::Null);
            }
            "disconnect" | "terminate" => {
                s.chan.respond(&request, Json::Null);
                return 0;
            }
            "threads" => s.chan.respond(&request, Json::obj(vec![("threads", Json::Arr(vec![Json::obj(vec![("id", Json::num(1)), ("name", Json::str("main"))])]))])),
            _ => s.chan.respond(&request, Json::Null),
        }
    }
    let program = program.unwrap_or_default();

    // Program output becomes `output` events.
    {
        let sink_session = session.clone();
        crate::stdlib::redirect_output(Some(Box::new(move |text: &str, error: bool| {
            if let Ok(mut s) = sink_session.try_borrow_mut() {
                s.chan.event("output", Json::obj(vec![("category", Json::str(if error { "stderr" } else { "stdout" })), ("output", Json::str(text))]));
            }
        })));
    }

    // The checker first, as `clpp-boot file.clp` does.
    let path = Path::new(&program);
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let checked = crate::analysis::analyze(path, &text, &|p: &Path| std::fs::read_to_string(p).ok());
    let errors: Vec<String> = checked
        .diags
        .iter()
        .filter(|d| d.severity == crate::analysis::Severity::Error)
        .map(|d| format!("{}:{}: error: {}\n", program, d.line, d.message))
        .collect();
    let exit_code = if !errors.is_empty() {
        crate::stdlib::write_out(&format!("{}not run: {} error(s)\n", errors.concat(), errors.len()), true);
        1
    } else {
        let mut interp = Interp::new(args);
        interp.debug = Some(Box::new(DapHook(session.clone())));
        let result = interp.run_file(path);
        interp.debug = None;
        match result {
            Ok(()) => 0,
            Err(message) => {
                if !message.contains("stopped by the debugger") {
                    crate::stdlib::write_out(&format!("{}\n", message), true);
                }
                1
            }
        }
    };
    crate::stdlib::redirect_output(None);

    let mut s = session.borrow_mut();
    s.chan.event("exited", Json::obj(vec![("exitCode", Json::num(exit_code as f64))]));
    s.chan.event("terminated", Json::obj(vec![]));
    // Answer until the editor disconnects.
    while let Some(request) = read_message(&mut s.chan.input) {
        let command = request.get("command").as_str().unwrap_or("").to_string();
        s.chan.respond(&request, Json::Null);
        if command == "disconnect" {
            break;
        }
    }
    exit_code
}

pub fn run() -> i32 {
    let stdin = std::io::stdin();
    let input = Box::new(std::io::BufReader::new(stdin));
    let output = Box::new(std::io::stdout());
    serve(input, output)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Framed requests, as an editor would send them.
    fn frames(requests: &[String]) -> Vec<u8> {
        let mut out = Vec::new();
        for r in requests {
            out.extend(format!("Content-Length: {}\r\n\r\n{}", r.len(), r).into_bytes());
        }
        out
    }

    /// Messages the adapter wrote.
    fn messages(bytes: &[u8]) -> Vec<Json> {
        let mut reader = std::io::BufReader::new(bytes);
        let mut list = Vec::new();
        while let Some(m) = read_message(&mut reader) {
            list.push(m);
        }
        list
    }

    struct Shared(Rc<RefCell<Vec<u8>>>);
    impl Write for Shared {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn breakpoint_variables_steps_and_output() {
        let dir = std::env::temp_dir().join(format!("clpp-dap-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("game.clp");
        std::fs::write(
            &file,
            "def Hero {\n    string Name\n    number Hp\n}\n\nnumber Heal(Hero h, number amount) {\n    number total = h.Hp + amount\n    return total\n}\n\nHero ada = Hero { Name = \"Ada\", Hp = 10 }\nnumber after = Heal(ada, 5)\npost(after)\n",
        )
        .unwrap();
        let path = file.to_string_lossy().replace('\\', "\\\\");
        let requests = vec![
            r#"{"seq":1,"type":"request","command":"initialize","arguments":{}}"#.to_string(),
            format!(r#"{{"seq":2,"type":"request","command":"launch","arguments":{{"program":"{}"}}}}"#, path),
            format!(r#"{{"seq":3,"type":"request","command":"setBreakpoints","arguments":{{"source":{{"path":"{}"}},"breakpoints":[{{"line":7}}]}}}}"#, path),
            r#"{"seq":4,"type":"request","command":"configurationDone"}"#.to_string(),
            r#"{"seq":5,"type":"request","command":"stackTrace","arguments":{"threadId":1}}"#.to_string(),
            r#"{"seq":6,"type":"request","command":"variables","arguments":{"variablesReference":1}}"#.to_string(),
            r#"{"seq":7,"type":"request","command":"evaluate","arguments":{"expression":"h.Name"}}"#.to_string(),
            r#"{"seq":8,"type":"request","command":"next","arguments":{"threadId":1}}"#.to_string(),
            r#"{"seq":9,"type":"request","command":"variables","arguments":{"variablesReference":1}}"#.to_string(),
            r#"{"seq":10,"type":"request","command":"stepOut","arguments":{"threadId":1}}"#.to_string(),
            r#"{"seq":11,"type":"request","command":"continue","arguments":{"threadId":1}}"#.to_string(),
            r#"{"seq":12,"type":"request","command":"disconnect"}"#.to_string(),
        ];
        let written = Rc::new(RefCell::new(Vec::new()));
        let code = serve(Box::new(std::io::Cursor::new(frames(&requests))), Box::new(Shared(written.clone())));
        assert_eq!(code, 0);
        let msgs = messages(&written.borrow());
        let reply = |seq: u64| msgs.iter().find(|m| m.get("request_seq").as_usize() == Some(seq as usize)).cloned().unwrap_or(Json::Null);
        let events: Vec<String> = msgs.iter().filter_map(|m| m.get("event").as_str().map(str::to_string)).collect();
        assert_eq!(events.iter().filter(|e| *e == "stopped").count(), 3, "breakpoint, next, stepOut: {:?}", events);
        // Paused inside Heal, called from the top level.
        let frames = reply(5).get("body").get("stackFrames").clone();
        assert_eq!(frames.at(0).get("name").as_str(), Some("game.Heal"));
        assert_eq!(frames.at(0).get("line").as_usize(), Some(7));
        assert!(frames.at(1).get("name").as_str().unwrap_or("").contains("top level"));
        let names: Vec<String> = match reply(6).get("body").get("variables") {
            Json::Arr(v) => v.iter().map(|x| format!("{}={}", x.get("name").as_str().unwrap_or(""), x.get("value").as_str().unwrap_or(""))).collect(),
            _ => Vec::new(),
        };
        assert!(names.contains(&"amount=5".to_string()) && names.iter().any(|n| n.starts_with("h=")), "{:?}", names);
        assert_eq!(reply(7).get("body").get("result").as_str(), Some("\"Ada\""));
        // After `next`, total exists.
        let after: Vec<String> = match reply(9).get("body").get("variables") {
            Json::Arr(v) => v.iter().map(|x| format!("{}={}", x.get("name").as_str().unwrap_or(""), x.get("value").as_str().unwrap_or(""))).collect(),
            _ => Vec::new(),
        };
        assert!(after.contains(&"total=15".to_string()), "{:?}", after);
        // The program's post() arrives as an output event, then it ends.
        assert!(msgs.iter().any(|m| m.get("event").as_str() == Some("output") && m.get("body").get("output").as_str() == Some("15\n")), "{:?}", events);
        assert!(events.contains(&"terminated".to_string()));
    }
}
