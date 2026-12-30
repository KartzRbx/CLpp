//! More `@clpp` modules, shared by both runtimes through stdlib.rs:
//! env, path, process, sys, io, url, regex, crypto, random, encoding,
//! semver, net and https. Everything is plain Rust (no dependencies);
//! https uses the system `curl` because TLS cannot be written here safely.

use super::{float, int, list, map, string, SVal};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, Read, Write};

// The members are listed in stdlib.rs CATALOG, with the older modules.

// The browser has no environment variables: there they live in this map.
#[cfg(target_arch = "wasm32")]
thread_local! {
    static ENV: std::cell::RefCell<std::collections::BTreeMap<String, String>> = const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}

fn env_get(key: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    return ENV.with(|e| e.borrow().get(key).cloned());
    #[cfg(not(target_arch = "wasm32"))]
    return std::env::var(key).ok();
}

fn env_set(key: &str, value: &str) {
    #[cfg(target_arch = "wasm32")]
    ENV.with(|e| e.borrow_mut().insert(key.to_string(), value.to_string()));
    #[cfg(not(target_arch = "wasm32"))]
    std::env::set_var(key, value);
}

fn env_all() -> Vec<(String, String)> {
    #[cfg(target_arch = "wasm32")]
    return ENV.with(|e| e.borrow().iter().map(|(k, v)| (k.clone(), v.clone())).collect());
    #[cfg(not(target_arch = "wasm32"))]
    return std::env::vars().collect();
}

/// The type checker's answer for `Sys.emptyLiterals`; only clpp-boot sets it.
pub static EMPTY_LITERALS: std::sync::OnceLock<fn(&str) -> Result<String, String>> = std::sync::OnceLock::new();

/// The same for `Sys.floatSites`.
pub static FLOAT_SITES: std::sync::OnceLock<fn(&str) -> Result<String, String>> = std::sync::OnceLock::new();

/// clpp-vm has no type checker: the compiler running on it (`clpp-boot
/// bootstrap`) asks the clpp-boot next to it.
fn ask_checker(known: Option<&fn(&str) -> Result<String, String>>, command: &str, path: &str) -> Result<String, String> {
    if let Some(f) = known {
        return f(path);
    }
    let boot = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name(if cfg!(windows) { "clpp-boot.exe" } else { "clpp-boot" });
    let output = std::process::Command::new(&boot)
        .args([command, path])
        .output()
        .map_err(|e| format!("the types of '{}' need clpp-boot next to clpp-vm ({}: {})", path, boot.display(), e))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

pub fn call(module: &str, member: &str, args: &[SVal], name: &str) -> Result<SVal, String> {
    let a = |i: usize| &args[i];
    let s = |i: usize| string(&args[i], name);
    if module == "notify" {
        return super::notify::call(member, args, name);
    }
    if module == "sys" {
        if let Some(v) = super::machine::call(member) {
            return Ok(v);
        }
    }
    Ok(match (module, member) {
        // ------------------------------------------------------------ env
        ("env", "get") => SVal::Str(env_get(s(0)?).unwrap_or_default()),
        ("env", "has") => SVal::Bool(env_get(s(0)?).is_some()),
        ("env", "set") => {
            let key = s(0)?;
            if key.is_empty() || key.contains('=') || key.contains('\0') {
                return Err(format!("{}: invalid variable name '{}'", name, key));
            }
            env_set(key, s(1)?);
            SVal::Null
        }
        ("env", "all") => {
            let mut vars = env_all();
            vars.sort();
            SVal::Map(vars.into_iter().map(|(k, v)| (SVal::Str(k), SVal::Str(v))).collect())
        }
        // ------------------------------------------------------------ path
        ("path", "separator") => SVal::Str("/".into()),
        ("path", "join") => {
            let (x, y) = (slashes(s(0)?), slashes(s(1)?));
            SVal::Str(if x.is_empty() {
                y
            } else if y.is_empty() {
                x
            } else if is_absolute(&y) {
                y
            } else {
                format!("{}/{}", x.trim_end_matches('/'), y.trim_start_matches('/'))
            })
        }
        ("path", "dir") => {
            let p = slashes(s(0)?);
            let p = p.trim_end_matches('/');
            SVal::Str(match p.rfind('/') {
                Some(0) => "/".into(),
                Some(i) => p[..i].to_string(),
                None => String::new(),
            })
        }
        ("path", "name") => SVal::Str(last_part(s(0)?)),
        ("path", "stem") => {
            let n = last_part(s(0)?);
            SVal::Str(match n.rfind('.') {
                Some(i) if i > 0 => n[..i].to_string(),
                _ => n,
            })
        }
        ("path", "extension") => {
            let n = last_part(s(0)?);
            SVal::Str(match n.rfind('.') {
                Some(i) if i > 0 => n[i + 1..].to_string(),
                _ => String::new(),
            })
        }
        ("path", "normalize") => SVal::Str(normalize(s(0)?)),
        ("path", "isAbsolute") => SVal::Bool(is_absolute(&slashes(s(0)?))),
        // ------------------------------------------------------------ process
        ("process", "run") => {
            let out = command(s(0)?, list(a(1), name)?, name)?
                .output()
                .map_err(|e| format!("{}: cannot start '{}': {}", name, s(0).unwrap_or(""), e))?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(format!("{}: '{}' failed with exit code {}{}", name, s(0)?, out.status.code().unwrap_or(-1), if err.is_empty() { String::new() } else { format!(": {}", err) }));
            }
            SVal::Str(String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"))
        }
        ("process", "status") => {
            let status = command(s(0)?, list(a(1), name)?, name)?
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map_err(|e| format!("{}: cannot start '{}': {}", name, s(0).unwrap_or(""), e))?;
            SVal::Int(status.code().unwrap_or(-1) as i64)
        }
        ("process", "exit") => {
            let _ = std::io::stdout().flush();
            let _ = std::io::stderr().flush();
            let code = int(a(0), name)? as i32;
            #[cfg(target_arch = "wasm32")]
            {
                #[link(wasm_import_module = "env")]
                extern "C" {
                    /// Ends the run (the page throws, which unwinds the program).
                    fn clpp_exit(code: i32);
                }
                unsafe { clpp_exit(code) };
            }
            std::process::exit(code);
        }
        // The browser has no processes: the playground is process 1, in "/".
        ("process", "pid") => SVal::Int(if cfg!(target_arch = "wasm32") { 1 } else { std::process::id() as i64 }),
        ("process", "cwd") => SVal::Str(if cfg!(target_arch = "wasm32") {
            "/".to_string()
        } else {
            std::env::current_dir().map(|d| slashes(&d.to_string_lossy())).unwrap_or_default()
        }),
        // ------------------------------------------------------------ sys
        ("sys", "os") => SVal::Str(if cfg!(target_arch = "wasm32") { "browser" } else { std::env::consts::OS }.into()),
        ("sys", "arch") => SVal::Str(std::env::consts::ARCH.into()),
        ("sys", "cpuCount") => SVal::Int(std::thread::available_parallelism().map(|n| n.get() as i64).unwrap_or(1)),
        ("sys", "hostname") => SVal::Str(first_env(&["COMPUTERNAME", "HOSTNAME"]).unwrap_or_else(|| {
            std::process::Command::new("hostname").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
        })),
        ("sys", "user") => SVal::Str(first_env(&["USERNAME", "USER", "LOGNAME"]).unwrap_or_default()),
        ("sys", "home") => SVal::Str(first_env(&["USERPROFILE", "HOME"]).map(|h| slashes(&h)).unwrap_or_default()),
        ("sys", "tempDir") => SVal::Str(if cfg!(target_arch = "wasm32") {
            "/tmp".to_string()
        } else {
            slashes(&std::env::temp_dir().to_string_lossy()).trim_end_matches('/').to_string()
        }),
        ("sys", "comptime") => SVal::Str(crate::vm::comptime_value(s(0)?).map_err(|e| format!("comptime failed: {}", e))?),
        ("sys", "emptyLiterals") => SVal::Str(ask_checker(EMPTY_LITERALS.get(), "empty-literals", s(0)?).map_err(|e| format!("{}: {}", name, e))?),
        ("sys", "floatSites") => SVal::Str(ask_checker(FLOAT_SITES.get(), "float-sites", s(0)?).map_err(|e| format!("{}: {}", name, e))?),
        ("sys", "newline") => SVal::Str(if cfg!(windows) { "\r\n" } else { "\n" }.into()),
        // ------------------------------------------------------------ io
        ("io", "write") => {
            super::write_out(&s(0)?, false);
            let _ = std::io::stdout().flush();
            SVal::Null
        }
        ("io", "writeError") => {
            super::write_out(&s(0)?, true);
            SVal::Null
        }
        ("io", "readLine") => SVal::Str(read_line()),
        ("io", "readAll") => {
            let mut text = String::new();
            let _ = std::io::stdin().read_to_string(&mut text);
            SVal::Str(text.replace("\r\n", "\n"))
        }
        ("io", "prompt") => {
            super::write_out(&s(0)?, false);
            let _ = std::io::stdout().flush();
            SVal::Str(read_line())
        }
        ("io", "isTerminal") => SVal::Bool(std::io::IsTerminal::is_terminal(&std::io::stdin())),
        // ------------------------------------------------------------ url
        ("url", "encode") => SVal::Str(url_encode(s(0)?)),
        ("url", "decode") => SVal::Str(url_decode(s(0)?)),
        ("url", "parse") => SVal::Map(url_parse(s(0)?).into_iter().map(|(k, v)| (SVal::Str(k.into()), SVal::Str(v))).collect()),
        ("url", "parseQuery") => SVal::Map(
            s(0)?
                .trim_start_matches('?')
                .split('&')
                .filter(|p| !p.is_empty())
                .map(|p| {
                    let (k, v) = p.split_once('=').unwrap_or((p, ""));
                    (SVal::Str(url_decode(k)), SVal::Str(url_decode(v)))
                })
                .collect(),
        ),
        ("url", "query") => {
            let mut parts = Vec::new();
            for (k, v) in map(a(0), name)? {
                parts.push(format!("{}={}", url_encode(&k.text()), url_encode(&v.text())));
            }
            SVal::Str(parts.join("&"))
        }
        // ------------------------------------------------------------ regex
        ("regex", "test") => SVal::Bool(Regex::new(s(0)?, name)?.find_at(&chars(s(1)?), 0).is_some()),
        ("regex", "find") => {
            let text = chars(s(1)?);
            SVal::Str(Regex::new(s(0)?, name)?.find_at(&text, 0).map(|c| slice(&text, c[0])).unwrap_or_default())
        }
        ("regex", "findAll") => {
            let text = chars(s(1)?);
            SVal::List(Regex::new(s(0)?, name)?.all(&text).into_iter().map(|c| SVal::Str(slice(&text, c[0]))).collect())
        }
        ("regex", "groups") => {
            let text = chars(s(1)?);
            SVal::List(match Regex::new(s(0)?, name)?.find_at(&text, 0) {
                Some(c) => c.into_iter().map(|g| SVal::Str(slice(&text, g))).collect(),
                None => Vec::new(),
            })
        }
        ("regex", "replace") => {
            let text = chars(s(1)?);
            let with: Vec<char> = s(2)?.chars().collect();
            let mut out = String::new();
            let mut last = 0;
            for c in Regex::new(s(0)?, name)?.all(&text) {
                let (start, end) = c[0].unwrap_or((last, last));
                out.extend(&text[last..start]);
                let mut i = 0;
                while i < with.len() {
                    if with[i] == '$' && i + 1 < with.len() && with[i + 1].is_ascii_digit() {
                        let g = with[i + 1].to_digit(10).unwrap_or(0) as usize;
                        out.push_str(&c.get(g).map(|g| slice(&text, *g)).unwrap_or_default());
                        i += 2;
                    } else {
                        out.push(with[i]);
                        i += 1;
                    }
                }
                last = end;
            }
            out.extend(&text[last..]);
            SVal::Str(out)
        }
        ("regex", "split") => {
            let text = chars(s(1)?);
            let mut parts = Vec::new();
            let mut last = 0;
            for c in Regex::new(s(0)?, name)?.all(&text) {
                let (start, end) = c[0].unwrap_or((last, last));
                if end == start {
                    continue;
                }
                parts.push(SVal::Str(text[last..start].iter().collect()));
                last = end;
            }
            parts.push(SVal::Str(text[last..].iter().collect()));
            SVal::List(parts)
        }
        ("regex", "escape") => SVal::Str(s(0)?.chars().fold(String::new(), |mut out, c| {
            if "\\.^$|?*+()[]{}".contains(c) {
                out.push('\\');
            }
            out.push(c);
            out
        })),
        // ------------------------------------------------------------ crypto
        ("crypto", "sha256") => SVal::Str(hex(&sha256(s(0)?.as_bytes()))),
        ("crypto", "hmacSha256") => SVal::Str(hex(&hmac_sha256(s(0)?.as_bytes(), s(1)?.as_bytes()))),
        ("crypto", "hash") => {
            let mut h: u64 = 0xcbf29ce484222325;
            for b in s(0)?.as_bytes() {
                h ^= *b as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
            SVal::Int(h as i64)
        }
        ("crypto", "uuid") => {
            let mut b = random_bytes(16);
            b[6] = (b[6] & 0x0f) | 0x40;
            b[8] = (b[8] & 0x3f) | 0x80;
            let h = hex(&b);
            SVal::Str(format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32]))
        }
        ("crypto", "randomHex") => {
            let n = int(a(0), name)?;
            if !(0..=4096).contains(&n) {
                return Err(format!("{}: bytes must be between 0 and 4096", name));
            }
            SVal::Str(hex(&random_bytes(n as usize)))
        }
        // ------------------------------------------------------------ random
        ("random", "seed") => {
            let v = int(a(0), name)? as u64;
            RNG.with(|r| r.set(v.wrapping_mul(0x9E3779B97F4A7C15) | 1));
            SVal::Null
        }
        ("random", "int") => {
            let (low, high) = (int(a(0), name)?, int(a(1), name)?);
            if low > high {
                return Err(format!("{}: low ({}) is greater than high ({})", name, low, high));
            }
            let span = (high as i128 - low as i128 + 1) as u128;
            SVal::Int((low as i128 + (next_random() as u128 % span) as i128) as i64)
        }
        ("random", "float") => SVal::Float(unit_random()),
        ("random", "chance") => SVal::Bool(unit_random() < float(a(0), name)?),
        ("random", "choice") => {
            let items = list(a(0), name)?;
            if items.is_empty() {
                return Err(format!("{}: the array is empty", name));
            }
            items[(next_random() % items.len() as u64) as usize].clone()
        }
        ("random", "shuffle") => {
            let mut items = list(a(0), name)?.clone();
            for i in (1..items.len()).rev() {
                let j = (next_random() % (i as u64 + 1)) as usize;
                items.swap(i, j);
            }
            SVal::List(items)
        }
        // ------------------------------------------------------------ encoding
        ("encoding", "base64") => SVal::Str(base64(s(0)?.as_bytes())),
        ("encoding", "fromBase64") => SVal::Str(String::from_utf8(from_base64(s(0)?, name)?).map_err(|_| format!("{}: the decoded bytes are not UTF-8 text", name))?),
        ("encoding", "hex") => SVal::Str(hex(s(0)?.as_bytes())),
        ("encoding", "fromHex") => {
            let text = s(0)?;
            if text.len() % 2 != 0 || !text.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(format!("{}: expected pairs of hex digits", name));
            }
            let bytes: Vec<u8> = (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap_or(0)).collect();
            SVal::Str(String::from_utf8(bytes).map_err(|_| format!("{}: the decoded bytes are not UTF-8 text", name))?)
        }
        ("encoding", "csv") => SVal::List(csv_parse(s(0)?).into_iter().map(|row| SVal::List(row.into_iter().map(SVal::Str).collect())).collect()),
        ("encoding", "toCsv") => {
            let mut out = String::new();
            for row in list(a(0), name)? {
                let cells: Vec<String> = list(row, name)?
                    .iter()
                    .map(|c| {
                        let t = c.text();
                        if t.contains([',', '"', '\n', '\r']) {
                            format!("\"{}\"", t.replace('"', "\"\""))
                        } else {
                            t
                        }
                    })
                    .collect();
                out.push_str(&cells.join(","));
                out.push('\n');
            }
            SVal::Str(out)
        }
        ("encoding", "toml") => toml_parse(s(0)?).map_err(|e| format!("{}: {}", name, e))?,
        ("encoding", "yaml") => yaml_parse(s(0)?).map_err(|e| format!("{}: {}", name, e))?,
        ("encoding", "escapeXml") => SVal::Str(
            s(0)?.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;"),
        ),
        ("encoding", "unescapeXml") => SVal::Str(xml_unescape(s(0)?)),
        // ------------------------------------------------------------ semver
        ("semver", "valid") => SVal::Bool(Version::parse(s(0)?).is_some()),
        ("semver", "parse") => {
            let v = Version::parse(s(0)?).ok_or_else(|| format!("{}: '{}' is not a version like 1.2.3", name, s(0).unwrap_or("")))?;
            SVal::Map(vec![
                (SVal::Str("major".into()), SVal::Str(v.nums[0].to_string())),
                (SVal::Str("minor".into()), SVal::Str(v.nums[1].to_string())),
                (SVal::Str("patch".into()), SVal::Str(v.nums[2].to_string())),
                (SVal::Str("pre".into()), SVal::Str(v.pre.join("."))),
                (SVal::Str("build".into()), SVal::Str(v.build.clone())),
            ])
        }
        ("semver", "compare") => {
            let x = Version::parse(s(0)?).ok_or_else(|| format!("{}: '{}' is not a version", name, s(0).unwrap_or("")))?;
            let y = Version::parse(s(1)?).ok_or_else(|| format!("{}: '{}' is not a version", name, s(1).unwrap_or("")))?;
            SVal::Int(match x.cmp(&y) {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
            })
        }
        ("semver", "satisfies") => {
            let v = Version::parse(s(0)?).ok_or_else(|| format!("{}: '{}' is not a version", name, s(0).unwrap_or("")))?;
            SVal::Bool(satisfies(&v, s(1)?).map_err(|e| format!("{}: {}", name, e))?)
        }
        ("semver", "bump") => {
            let v = Version::parse(s(0)?).ok_or_else(|| format!("{}: '{}' is not a version", name, s(0).unwrap_or("")))?;
            let [mut a1, mut b, mut c] = v.nums;
            match s(1)? {
                "major" => {
                    a1 += 1;
                    b = 0;
                    c = 0;
                }
                "minor" => {
                    b += 1;
                    c = 0;
                }
                "patch" => {
                    if v.pre.is_empty() {
                        c += 1;
                    }
                }
                other => return Err(format!("{}: part must be \"major\", \"minor\" or \"patch\", got \"{}\"", name, other)),
            }
            SVal::Str(format!("{}.{}.{}", a1, b, c))
        }
        // ------------------------------------------------------------ net
        ("net", "connect") => {
            let stream = std::net::TcpStream::connect((s(0)?, port(a(1), name)?)).map_err(|e| format!("{}: {}:{}: {}", name, s(0).unwrap_or(""), port(a(1), name).unwrap_or(0), e))?;
            SVal::Int(store(Handle::Stream(stream)))
        }
        ("net", "listen") => {
            let listener = std::net::TcpListener::bind((s(0)?, port(a(1), name)?)).map_err(|e| format!("{}: {}", name, e))?;
            SVal::Int(store(Handle::Listener(listener)))
        }
        ("net", "accept") => {
            let id = int(a(0), name)?;
            let stream = with_handle(id, name, |h| match h {
                Handle::Listener(l) => l.accept().map(|(s, _)| s).map_err(|e| e.to_string()),
                _ => Err("not a listener (use the id Net.listen returned)".into()),
            })?;
            SVal::Int(store(Handle::Stream(stream)))
        }
        ("net", "send") => {
            let text = s(1)?.to_string();
            with_handle(int(a(0), name)?, name, |h| match h {
                Handle::Stream(st) => st.write_all(text.as_bytes()).map_err(|e| e.to_string()),
                _ => Err("not a TCP connection".into()),
            })?;
            SVal::Null
        }
        ("net", "receive") => {
            let max = int(a(1), name)?.clamp(1, 16 * 1024 * 1024) as usize;
            let bytes = with_handle(int(a(0), name)?, name, |h| match h {
                Handle::Stream(st) => {
                    let mut buf = vec![0u8; max];
                    let n = st.read(&mut buf).map_err(|e| e.to_string())?;
                    buf.truncate(n);
                    Ok(buf)
                }
                _ => Err("not a TCP connection".into()),
            })?;
            SVal::Str(String::from_utf8_lossy(&bytes).to_string())
        }
        ("net", "udpOpen") => {
            let socket = std::net::UdpSocket::bind((s(0)?, port(a(1), name)?)).map_err(|e| format!("{}: {}", name, e))?;
            SVal::Int(store(Handle::Udp(socket)))
        }
        ("net", "udpSend") => {
            let (host, p, text) = (s(1)?.to_string(), port(a(2), name)?, s(3)?.to_string());
            with_handle(int(a(0), name)?, name, |h| match h {
                Handle::Udp(u) => u.send_to(text.as_bytes(), (host.as_str(), p)).map(|_| ()).map_err(|e| e.to_string()),
                _ => Err("not a UDP socket".into()),
            })?;
            SVal::Null
        }
        ("net", "udpReceive") => {
            let max = int(a(1), name)?.clamp(1, 65536) as usize;
            let bytes = with_handle(int(a(0), name)?, name, |h| match h {
                Handle::Udp(u) => {
                    let mut buf = vec![0u8; max];
                    let (n, _) = u.recv_from(&mut buf).map_err(|e| e.to_string())?;
                    buf.truncate(n);
                    Ok(buf)
                }
                _ => Err("not a UDP socket".into()),
            })?;
            SVal::Str(String::from_utf8_lossy(&bytes).to_string())
        }
        ("net", "localPort") => SVal::Int(with_handle(int(a(0), name)?, name, |h| {
            match h {
                Handle::Stream(st) => st.local_addr(),
                Handle::Listener(l) => l.local_addr(),
                Handle::Udp(u) => u.local_addr(),
            }
            .map(|addr| addr.port() as i64)
            .map_err(|e| e.to_string())
        })?),
        ("net", "timeout") => {
            let ms = int(a(1), name)?;
            let t = if ms <= 0 { None } else { Some(std::time::Duration::from_millis(ms as u64)) };
            with_handle(int(a(0), name)?, name, |h| match h {
                Handle::Stream(st) => st.set_read_timeout(t).map_err(|e| e.to_string()),
                Handle::Udp(u) => u.set_read_timeout(t).map_err(|e| e.to_string()),
                Handle::Listener(_) => Err("a listener has no timeout: close it to stop waiting".into()),
            })?;
            SVal::Null
        }
        ("net", "close") => {
            let id = int(a(0), name)?;
            if HANDLES.with(|h| h.borrow_mut().remove(&id)).is_none() {
                return Err(format!("{}: no open connection, listener or socket with id {}", name, id));
            }
            SVal::Null
        }
        // ------------------------------------------------------------ https
        ("https", "get") => SVal::Str(curl(&["-sS", "-L", "--fail-with-body", s(0)?], name)?),
        ("https", "post") => {
            let header = format!("Content-Type: {}", s(1)?);
            SVal::Str(curl_with_input(&["-sS", "-L", "--fail-with-body", "-X", "POST", "-H", &header, "--data-binary", "@-", s(0)?], s(2)?, name)?)
        }
        ("https", "status") => {
            let out = std::process::Command::new("curl")
                .args(["-s", "-o", if cfg!(windows) { "NUL" } else { "/dev/null" }, "-w", "%{http_code}", s(0)?])
                .output()
                .map_err(|e| format!("{}: curl is needed for https ({})", name, e))?;
            SVal::Int(String::from_utf8_lossy(&out.stdout).trim().parse().unwrap_or(0))
        }
        ("https", "download") => {
            super::checked_path(s(1)?, "Https.download")?;
            curl(&["-sS", "-L", "--fail", "-o", s(1)?, s(0)?], name)?;
            SVal::Null
        }
        _ => return Err(format!("{} is not implemented", name)),
    })
}

// ==================================================================== helpers

fn slashes(p: &str) -> String {
    p.replace('\\', "/")
}

fn is_absolute(p: &str) -> bool {
    p.starts_with('/') || (p.len() >= 3 && p.as_bytes()[1] == b':' && (p.as_bytes()[2] == b'/' || p.as_bytes()[2] == b'\\'))
}

fn last_part(p: &str) -> String {
    slashes(p).trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string()
}

fn normalize(p: &str) -> String {
    let p = slashes(p);
    let absolute = p.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in p.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if matches!(parts.last(), Some(last) if *last != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    if absolute {
        format!("/{}", joined)
    } else if joined.is_empty() {
        ".".into()
    } else {
        joined
    }
}

fn first_env(names: &[&str]) -> Option<String> {
    names.iter().find_map(|n| env_get(n).filter(|v| !v.is_empty()))
}

fn command(program: &str, args: &[SVal], name: &str) -> Result<std::process::Command, String> {
    let mut c = std::process::Command::new(program);
    for a in args {
        c.arg(string(a, name)?);
    }
    Ok(c)
}

fn read_line() -> String {
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    line.trim_end_matches(['\n', '\r']).to_string()
}

fn chars(s: &str) -> Vec<char> {
    s.chars().collect()
}

fn slice(text: &[char], span: Option<(usize, usize)>) -> String {
    span.map(|(a, b)| text[a..b].iter().collect()).unwrap_or_default()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

// ------------------------------------------------------------------ url

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => match std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                Some(v) => {
                    out.push(v);
                    i += 3;
                    continue;
                }
                None => out.push(b'%'),
            },
            b'+' => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn url_parse(url: &str) -> Vec<(&'static str, String)> {
    let (rest, fragment) = url.split_once('#').unwrap_or((url, ""));
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (scheme, rest) = match rest.split_once("://") {
        Some((s, r)) => (s.to_string(), r),
        None => (String::new(), rest),
    };
    let (authority, path) = if scheme.is_empty() {
        ("", rest.to_string())
    } else {
        match rest.find('/') {
            Some(i) => (&rest[..i], rest[i..].to_string()),
            None => (rest, String::new()),
        }
    };
    let (user, hostport) = match authority.rsplit_once('@') {
        Some((u, h)) => (u.to_string(), h),
        None => (String::new(), authority),
    };
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty() => (h.to_string(), p.to_string()),
        _ => (hostport.to_string(), String::new()),
    };
    vec![
        ("scheme", scheme),
        ("user", user),
        ("host", host),
        ("port", port),
        ("path", path),
        ("query", query.to_string()),
        ("fragment", fragment.to_string()),
    ]
}

// ------------------------------------------------------------------ regex

#[derive(Clone, Debug)]
enum ClassItem {
    Range(char, char),
    Digit(bool),
    Word(bool),
    Space(bool),
}

#[derive(Clone, Debug)]
enum Re {
    Lit(char),
    Any,
    Class(Vec<ClassItem>, bool),
    Start,
    End,
    WordBoundary(bool),
    Group(Vec<Vec<Re>>, Option<usize>),
    Repeat(Box<Re>, usize, usize, bool),
}

struct Regex {
    root: Re,
    groups: usize,
}

type Caps = Vec<Option<(usize, usize)>>;

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Regex {
    fn new(pattern: &str, name: &str) -> Result<Regex, String> {
        let chars: Vec<char> = pattern.chars().collect();
        let mut p = ReParser { chars, pos: 0, groups: 1 };
        let alts = p.alternation().map_err(|e| format!("{}: invalid pattern '{}': {}", name, pattern, e))?;
        if p.pos < p.chars.len() {
            return Err(format!("{}: invalid pattern '{}': unmatched ')'", name, pattern));
        }
        Ok(Regex { root: Re::Group(alts, Some(0)), groups: p.groups })
    }

    fn find_at(&self, text: &[char], from: usize) -> Option<Caps> {
        for start in from..=text.len() {
            let caps = RefCell::new(vec![None; self.groups]);
            let m = Matcher { text, caps: &caps };
            if m.node(&self.root, start, &|p| Some(p)).is_some() {
                return Some(caps.into_inner());
            }
        }
        None
    }

    fn all(&self, text: &[char]) -> Vec<Caps> {
        let mut out = Vec::new();
        let mut from = 0;
        while from <= text.len() {
            let Some(c) = self.find_at(text, from) else { break };
            let (start, end) = c[0].unwrap_or((from, from));
            from = if end == start { end + 1 } else { end };
            out.push(c);
        }
        out
    }
}

struct ReParser {
    chars: Vec<char>,
    pos: usize,
    groups: usize,
}

impl ReParser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn alternation(&mut self) -> Result<Vec<Vec<Re>>, String> {
        let mut alts = vec![self.sequence()?];
        while self.peek() == Some('|') {
            self.pos += 1;
            alts.push(self.sequence()?);
        }
        Ok(alts)
    }

    fn sequence(&mut self) -> Result<Vec<Re>, String> {
        let mut seq = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            let atom = self.atom()?;
            seq.push(self.quantifier(atom)?);
        }
        Ok(seq)
    }

    fn quantifier(&mut self, atom: Re) -> Result<Re, String> {
        let (min, max) = match self.peek() {
            Some('*') => (0, usize::MAX),
            Some('+') => (1, usize::MAX),
            Some('?') => (0, 1),
            Some('{') => {
                let close = self.chars[self.pos..].iter().position(|c| *c == '}').ok_or("unclosed '{'")?;
                let inside: String = self.chars[self.pos + 1..self.pos + close].iter().collect();
                let (lo, hi) = match inside.split_once(',') {
                    Some((lo, "")) => (lo.trim().parse().map_err(|_| "bad {m,}")?, usize::MAX),
                    Some((lo, hi)) => (lo.trim().parse().map_err(|_| "bad {m,n}")?, hi.trim().parse().map_err(|_| "bad {m,n}")?),
                    None => {
                        let n = inside.trim().parse().map_err(|_| "bad {n}")?;
                        (n, n)
                    }
                };
                self.pos += close;
                (lo, hi)
            }
            _ => return Ok(atom),
        };
        if matches!(atom, Re::Start | Re::End | Re::WordBoundary(_)) {
            return Err("nothing to repeat".into());
        }
        self.pos += 1;
        let greedy = if self.peek() == Some('?') {
            self.pos += 1;
            false
        } else {
            true
        };
        Ok(Re::Repeat(Box::new(atom), min, max, greedy))
    }

    fn escape_item(c: char) -> Option<ClassItem> {
        Some(match c {
            'd' => ClassItem::Digit(true),
            'D' => ClassItem::Digit(false),
            'w' => ClassItem::Word(true),
            'W' => ClassItem::Word(false),
            's' => ClassItem::Space(true),
            'S' => ClassItem::Space(false),
            _ => return None,
        })
    }

    fn escaped_char(c: char) -> char {
        match c {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            other => other,
        }
    }

    fn atom(&mut self) -> Result<Re, String> {
        let c = self.peek().ok_or("unexpected end")?;
        self.pos += 1;
        Ok(match c {
            '.' => Re::Any,
            '^' => Re::Start,
            '$' => Re::End,
            '*' | '+' | '?' | '{' => return Err(format!("nothing to repeat before '{}'", c)),
            '(' => {
                let capture = if self.chars[self.pos..].starts_with(&['?', ':']) {
                    self.pos += 2;
                    None
                } else {
                    self.groups += 1;
                    Some(self.groups - 1)
                };
                let alts = self.alternation()?;
                if self.peek() != Some(')') {
                    return Err("unclosed '('".into());
                }
                self.pos += 1;
                Re::Group(alts, capture)
            }
            '[' => {
                let negated = self.peek() == Some('^');
                if negated {
                    self.pos += 1;
                }
                let mut items = Vec::new();
                let mut first = true;
                loop {
                    let c = self.peek().ok_or("unclosed '['")?;
                    if c == ']' && !first {
                        self.pos += 1;
                        break;
                    }
                    first = false;
                    self.pos += 1;
                    let lo = if c == '\\' {
                        let e = self.peek().ok_or("unfinished escape")?;
                        self.pos += 1;
                        if let Some(item) = Self::escape_item(e) {
                            items.push(item);
                            continue;
                        }
                        Self::escaped_char(e)
                    } else {
                        c
                    };
                    if self.peek() == Some('-') && self.chars.get(self.pos + 1).map(|c| *c != ']').unwrap_or(false) {
                        self.pos += 1;
                        let mut hi = self.peek().ok_or("unclosed '['")?;
                        self.pos += 1;
                        if hi == '\\' {
                            hi = Self::escaped_char(self.peek().ok_or("unfinished escape")?);
                            self.pos += 1;
                        }
                        if hi < lo {
                            return Err(format!("bad range {}-{}", lo, hi));
                        }
                        items.push(ClassItem::Range(lo, hi));
                    } else {
                        items.push(ClassItem::Range(lo, lo));
                    }
                }
                Re::Class(items, negated)
            }
            '\\' => {
                let e = self.peek().ok_or("unfinished escape")?;
                self.pos += 1;
                match e {
                    'b' => Re::WordBoundary(true),
                    'B' => Re::WordBoundary(false),
                    _ => match Self::escape_item(e) {
                        Some(item) => Re::Class(vec![item], false),
                        None => Re::Lit(Self::escaped_char(e)),
                    },
                }
            }
            other => Re::Lit(other),
        })
    }
}

struct Matcher<'a> {
    text: &'a [char],
    caps: &'a RefCell<Caps>,
}

impl<'a> Matcher<'a> {
    fn seq(&self, nodes: &[Re], pos: usize, k: &dyn Fn(usize) -> Option<usize>) -> Option<usize> {
        match nodes.split_first() {
            None => k(pos),
            Some((n, rest)) => self.node(n, pos, &|p| self.seq(rest, p, k)),
        }
    }

    fn class_has(items: &[ClassItem], c: char) -> bool {
        items.iter().any(|i| match i {
            ClassItem::Range(a, b) => *a <= c && c <= *b,
            ClassItem::Digit(yes) => c.is_ascii_digit() == *yes,
            ClassItem::Word(yes) => is_word(c) == *yes,
            ClassItem::Space(yes) => c.is_whitespace() == *yes,
        })
    }

    fn node(&self, n: &Re, pos: usize, k: &dyn Fn(usize) -> Option<usize>) -> Option<usize> {
        let at = self.text.get(pos).copied();
        match n {
            Re::Lit(c) => (at == Some(*c)).then(|| k(pos + 1)).flatten(),
            Re::Any => at.filter(|c| *c != '\n').and_then(|_| k(pos + 1)),
            Re::Class(items, negated) => at.filter(|c| Self::class_has(items, *c) != *negated).and_then(|_| k(pos + 1)),
            Re::Start => (pos == 0).then(|| k(pos)).flatten(),
            Re::End => (pos == self.text.len()).then(|| k(pos)).flatten(),
            Re::WordBoundary(yes) => {
                let before = pos > 0 && is_word(self.text[pos - 1]);
                let after = at.map(is_word).unwrap_or(false);
                ((before != after) == *yes).then(|| k(pos)).flatten()
            }
            Re::Group(alts, capture) => {
                for alt in alts {
                    let r = self.seq(alt, pos, &|end| match capture {
                        Some(i) => {
                            let saved = self.caps.borrow()[*i];
                            self.caps.borrow_mut()[*i] = Some((pos, end));
                            let r = k(end);
                            if r.is_none() {
                                self.caps.borrow_mut()[*i] = saved;
                            }
                            r
                        }
                        None => k(end),
                    });
                    if r.is_some() {
                        return r;
                    }
                }
                None
            }
            Re::Repeat(inner, min, max, greedy) => self.repeat(inner, *min, *max, *greedy, pos, 0, k),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn repeat(&self, inner: &Re, min: usize, max: usize, greedy: bool, pos: usize, count: usize, k: &dyn Fn(usize) -> Option<usize>) -> Option<usize> {
        let more = || {
            if count >= max {
                return None;
            }
            self.node(inner, pos, &|p| {
                if p == pos && count >= min {
                    None // an empty step would repeat forever
                } else {
                    self.repeat(inner, min, max, greedy, p, count + 1, k)
                }
            })
        };
        if count < min {
            return more();
        }
        if greedy {
            more().or_else(|| k(pos))
        } else {
            k(pos).or_else(more)
        }
    }
}

// ------------------------------------------------------------------ crypto

fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
        0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
        0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
        0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i]);
        }
    }
    let mut out = [0u8; 32];
    for i in 0..8 {
        out[4 * i..4 * i + 4].copy_from_slice(&h[i].to_be_bytes());
    }
    out
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k = if key.len() > 64 { sha256(key).to_vec() } else { key.to_vec() };
    k.resize(64, 0);
    let inner: Vec<u8> = k.iter().map(|b| b ^ 0x36).chain(data.iter().copied()).collect();
    let inner_hash = sha256(&inner);
    let outer: Vec<u8> = k.iter().map(|b| b ^ 0x5c).chain(inner_hash.iter().copied()).collect();
    sha256(&outer)
}

/// Random bytes seeded by the operating system (through the keys Rust's
/// hash maps draw from it), mixed with time and a counter.
fn random_bytes(n: usize) -> Vec<u8> {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    thread_local!(static COUNTER: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });
    let mut out = Vec::with_capacity(n + 8);
    while out.len() < n {
        let mut h = RandomState::new().build_hasher();
        let c = COUNTER.with(|c| {
            c.set(c.get().wrapping_add(1));
            c.get()
        });
        h.write_u64(c);
        h.write_u64(crate::stdlib::now_millis().to_bits());
        out.extend_from_slice(&h.finish().to_le_bytes());
    }
    out.truncate(n);
    out
}

// ------------------------------------------------------------------ random

thread_local! {
    static RNG: std::cell::Cell<u64> = std::cell::Cell::new({
        let b = random_bytes(8);
        u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) | 1
    });
}

/// xorshift64*: fast and good enough for games and simulations.
fn next_random() -> u64 {
    RNG.with(|r| {
        let mut x = r.get();
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        r.set(x);
        x.wrapping_mul(0x2545F4914F6CDD1D)
    })
}

fn unit_random() -> f64 {
    (next_random() >> 11) as f64 / (1u64 << 53) as f64
}

// ------------------------------------------------------------------ encoding

const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(data: &[u8]) -> String {
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(B64[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn from_base64(text: &str, name: &str) -> Result<Vec<u8>, String> {
    let clean: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0;
    for b in clean {
        if b == b'=' {
            break;
        }
        let v = B64.iter().position(|c| *c == b).or_else(|| match b {
            b'-' => Some(62),
            b'_' => Some(63),
            _ => None,
        });
        let v = v.ok_or_else(|| format!("{}: '{}' is not a Base64 character", name, b as char))? as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

fn csv_parse(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        any = true;
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => quoted = true,
            ',' => row.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                any = false;
            }
            other => field.push(other),
        }
    }
    if any || !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

fn xml_unescape(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';') else { break };
        let entity = &rest[1..end];
        let replaced = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => u32::from_str_radix(&entity[2..], 16).ok().and_then(char::from_u32),
            _ if entity.starts_with('#') => entity[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match replaced {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A scalar written in TOML or YAML: number, bool, null or text.
fn scalar(raw: &str, yaml: bool) -> Result<SVal, String> {
    let t = raw.trim();
    if t.len() >= 2 && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\''))) {
        let inner = &t[1..t.len() - 1];
        if t.starts_with('\'') {
            return Ok(SVal::Str(inner.replace("''", "'")));
        }
        let mut out = String::new();
        let mut it = inner.chars();
        while let Some(c) = it.next() {
            if c == '\\' {
                match it.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') => out.push('\r'),
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some(o) => {
                        out.push('\\');
                        out.push(o);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(c);
            }
        }
        return Ok(SVal::Str(out));
    }
    if t.starts_with('[') && t.ends_with(']') {
        let inner = &t[1..t.len() - 1];
        let mut items = Vec::new();
        let mut depth = 0;
        let mut quote: Option<char> = None;
        let mut current = String::new();
        for c in inner.chars() {
            match quote {
                Some(q) => {
                    current.push(c);
                    if c == q {
                        quote = None;
                    }
                }
                None => match c {
                    '"' | '\'' => {
                        quote = Some(c);
                        current.push(c);
                    }
                    '[' => {
                        depth += 1;
                        current.push(c);
                    }
                    ']' => {
                        depth -= 1;
                        current.push(c);
                    }
                    ',' if depth == 0 => items.push(std::mem::take(&mut current)),
                    _ => current.push(c),
                },
            }
        }
        if !current.trim().is_empty() {
            items.push(current);
        }
        return Ok(SVal::List(items.iter().filter(|i| !i.trim().is_empty()).map(|i| scalar(i, yaml)).collect::<Result<_, _>>()?));
    }
    match t {
        "true" => return Ok(SVal::Bool(true)),
        "false" => return Ok(SVal::Bool(false)),
        _ => {}
    }
    if yaml {
        match t {
            "" | "~" | "null" => return Ok(SVal::Null),
            "yes" | "on" => return Ok(SVal::Bool(true)),
            "no" | "off" => return Ok(SVal::Bool(false)),
            _ => {}
        }
    }
    let digits = t.replace('_', "");
    if let Ok(i) = digits.parse::<i64>() {
        return Ok(SVal::Int(i));
    }
    if digits.contains(['.', 'e', 'E']) {
        if let Ok(f) = digits.parse::<f64>() {
            return Ok(SVal::Float(f));
        }
    }
    if yaml {
        return Ok(SVal::Str(t.to_string()));
    }
    Err(format!("cannot read the value '{}' (text needs quotes in TOML)", t))
}

/// Removes a `#` comment that is not inside quotes.
fn strip_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    for (i, c) in line.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' => return &line[..i],
            None => {}
        }
    }
    line
}

fn map_insert(map: &mut Vec<(SVal, SVal)>, key: &str, value: SVal) {
    match map.iter_mut().find(|(k, _)| matches!(k, SVal::Str(s) if s == key)) {
        Some(slot) => slot.1 = value,
        None => map.push((SVal::Str(key.to_string()), value)),
    }
}

fn map_child<'m>(map: &'m mut Vec<(SVal, SVal)>, key: &str) -> Result<&'m mut Vec<(SVal, SVal)>, String> {
    if !map.iter().any(|(k, _)| matches!(k, SVal::Str(s) if s == key)) {
        map.push((SVal::Str(key.to_string()), SVal::Map(Vec::new())));
    }
    match map.iter_mut().find(|(k, _)| matches!(k, SVal::Str(s) if s == key)) {
        Some((_, SVal::Map(m))) => Ok(m),
        _ => Err(format!("'{}' is both a value and a table", key)),
    }
}

fn toml_key(k: &str) -> String {
    let k = k.trim();
    k.trim_matches('"').to_string()
}

pub(super) fn toml_parse(text: &str) -> Result<SVal, String> {
    let mut root: Vec<(SVal, SVal)> = Vec::new();
    let mut table: Vec<String> = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("[[") {
            return Err(format!("line {}: arrays of tables ([[...]]) are not supported", n + 1));
        }
        if line.starts_with('[') {
            let name = line.trim_start_matches('[').trim_end_matches(']');
            table = name.split('.').map(toml_key).collect();
            let mut m = &mut root;
            for part in &table {
                m = map_child(m, part)?;
            }
            continue;
        }
        let (key, value) = line.split_once('=').ok_or_else(|| format!("line {}: expected key = value", n + 1))?;
        let value = scalar(value, false).map_err(|e| format!("line {}: {}", n + 1, e))?;
        let path: Vec<String> = key.split('.').map(toml_key).collect();
        let mut m = &mut root;
        for part in table.iter().chain(path[..path.len() - 1].iter()) {
            m = map_child(m, part)?;
        }
        map_insert(m, &path[path.len() - 1], value);
    }
    Ok(SVal::Map(root))
}

fn yaml_parse(text: &str) -> Result<SVal, String> {
    let lines: Vec<(usize, usize, String)> = text
        .lines()
        .enumerate()
        .filter_map(|(n, raw)| {
            let no_comment = strip_comment(raw);
            if no_comment.trim().is_empty() || no_comment.trim() == "---" {
                return None;
            }
            let indent = no_comment.len() - no_comment.trim_start().len();
            Some((n + 1, indent, no_comment.trim().to_string()))
        })
        .collect();
    let mut pos = 0;
    let value = yaml_block(&lines, &mut pos, 0)?;
    if pos < lines.len() {
        return Err(format!("line {}: unexpected indentation", lines[pos].0));
    }
    Ok(value)
}

fn yaml_block(lines: &[(usize, usize, String)], pos: &mut usize, indent: usize) -> Result<SVal, String> {
    let Some((_, first_indent, first)) = lines.get(*pos) else { return Ok(SVal::Null) };
    if *first_indent < indent {
        return Ok(SVal::Null);
    }
    let indent = *first_indent;
    if first.starts_with("- ") || first == "-" {
        let mut items = Vec::new();
        while let Some((n, ind, text)) = lines.get(*pos) {
            if *ind != indent || !(text.starts_with("- ") || text == "-") {
                if *ind > indent {
                    return Err(format!("line {}: unexpected indentation", n));
                }
                break;
            }
            let rest = text[1..].trim().to_string();
            *pos += 1;
            if rest.is_empty() {
                items.push(yaml_block(lines, pos, indent + 1)?);
            } else if let Some((k, v)) = yaml_pair(&rest) {
                // `- name: x` starts a mapping inside the list item.
                let mut m = Vec::new();
                let v = if v.is_empty() { yaml_block(lines, pos, indent + 1)? } else { scalar(&v, true)? };
                map_insert(&mut m, &k, v);
                if let Some((_, next_indent, _)) = lines.get(*pos) {
                    if *next_indent > indent {
                        if let SVal::Map(more) = yaml_block(lines, pos, indent + 1)? {
                            for (k, v) in more {
                                m.push((k, v));
                            }
                        }
                    }
                }
                items.push(SVal::Map(m));
            } else {
                items.push(scalar(&rest, true)?);
            }
        }
        return Ok(SVal::List(items));
    }
    let mut m = Vec::new();
    while let Some((n, ind, text)) = lines.get(*pos) {
        if *ind != indent {
            if *ind > indent {
                return Err(format!("line {}: unexpected indentation", n));
            }
            break;
        }
        let (k, v) = yaml_pair(text).ok_or_else(|| format!("line {}: expected key: value", n))?;
        *pos += 1;
        let value = if v.is_empty() { yaml_block(lines, pos, indent + 1)? } else { scalar(&v, true)? };
        map_insert(&mut m, &k, value);
    }
    Ok(SVal::Map(m))
}

fn yaml_pair(text: &str) -> Option<(String, String)> {
    let mut quote: Option<char> = None;
    for (i, c) in text.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == ':' && (i + 1 == text.len() || text[i + 1..].starts_with(' ')) => {
                let key = text[..i].trim().trim_matches(|c| c == '"' || c == '\'').to_string();
                return Some((key, text[i + 1..].trim().to_string()));
            }
            None => {}
        }
    }
    None
}

// ------------------------------------------------------------------ semver

#[derive(PartialEq, Eq)]
struct Version {
    nums: [u64; 3],
    pre: Vec<String>,
    build: String,
}

impl Version {
    fn parse(text: &str) -> Option<Version> {
        let t = text.trim().trim_start_matches('v');
        let (t, build) = t.split_once('+').map(|(a, b)| (a, b.to_string())).unwrap_or((t, String::new()));
        let (core, pre) = t.split_once('-').map(|(a, b)| (a, b.split('.').map(String::from).collect())).unwrap_or((t, Vec::new()));
        let parts: Vec<&str> = core.split('.').collect();
        if parts.len() != 3 || parts.iter().any(|p| p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) || (p.len() > 1 && p.starts_with('0'))) {
            return None;
        }
        Some(Version { nums: [parts[0].parse().ok()?, parts[1].parse().ok()?, parts[2].parse().ok()?], pre, build })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        match self.nums.cmp(&other.nums) {
            Equal => {}
            o => return o,
        }
        match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => return Equal,
            (true, false) => return Greater,
            (false, true) => return Less,
            _ => {}
        }
        for (a, b) in self.pre.iter().zip(&other.pre) {
            let o = match (a.parse::<u64>(), b.parse::<u64>()) {
                (Ok(x), Ok(y)) => x.cmp(&y),
                (Ok(_), Err(_)) => Less,
                (Err(_), Ok(_)) => Greater,
                _ => a.cmp(b),
            };
            if o != Equal {
                return o;
            }
        }
        self.pre.len().cmp(&other.pre.len())
    }
}

/// `1.2`, `1.x`, `1` as a lower version and how many parts were written.
fn partial(text: &str) -> Result<([u64; 3], usize), String> {
    let mut nums = [0u64; 3];
    let mut written = 0;
    for (i, p) in text.split('.').enumerate() {
        if i > 2 {
            return Err(format!("'{}' has too many parts", text));
        }
        if p == "x" || p == "X" || p == "*" {
            break;
        }
        nums[i] = p.parse().map_err(|_| format!("'{}' is not a version", text))?;
        written = i + 1;
    }
    Ok((nums, written))
}

fn satisfies(v: &Version, range: &str) -> Result<bool, String> {
    for alternative in range.split("||") {
        let mut ok = true;
        for raw in alternative.split_whitespace() {
            let (op, rest) = ["^", "~", ">=", "<=", ">", "<", "="].iter().find_map(|op| raw.strip_prefix(op).map(|r| (*op, r))).unwrap_or(("", raw));
            let rest = rest.trim_start_matches('v');
            let full = Version::parse(rest);
            let (nums, written) = match &full {
                Some(f) => (f.nums, 3),
                None => partial(rest)?,
            };
            let at = |n: [u64; 3]| Version { nums: n, pre: Vec::new(), build: String::new() };
            let low = full.unwrap_or_else(|| at(nums));
            let next = |i: usize| {
                let mut n = nums;
                n[i] += 1;
                for j in i + 1..3 {
                    n[j] = 0;
                }
                at(n)
            };
            let pass = match op {
                ">=" => *v >= low,
                ">" => *v > low,
                "<=" => *v <= low,
                "<" => *v < low,
                "^" => {
                    let i = if nums[0] > 0 { 0 } else if nums[1] > 0 || written < 3 { 1.min(written.saturating_sub(1)) } else { 2 };
                    *v >= low && *v < next(i)
                }
                "~" => *v >= low && *v < next(if written >= 2 { 1 } else { 0 }),
                _ => {
                    if written == 3 {
                        *v == low
                    } else if written == 0 {
                        true
                    } else {
                        *v >= low && *v < next(written - 1)
                    }
                }
            };
            ok &= pass;
        }
        if ok {
            return Ok(true);
        }
    }
    Ok(false)
}

// ------------------------------------------------------------------ net

enum Handle {
    Stream(std::net::TcpStream),
    Listener(std::net::TcpListener),
    Udp(std::net::UdpSocket),
}

thread_local! {
    static HANDLES: RefCell<HashMap<i64, Handle>> = RefCell::new(HashMap::new());
    static NEXT_HANDLE: std::cell::Cell<i64> = const { std::cell::Cell::new(1) };
}

fn store(h: Handle) -> i64 {
    let id = NEXT_HANDLE.with(|n| {
        let id = n.get();
        n.set(id + 1);
        id
    });
    HANDLES.with(|m| m.borrow_mut().insert(id, h));
    id
}

fn with_handle<T>(id: i64, name: &str, f: impl FnOnce(&mut Handle) -> Result<T, String>) -> Result<T, String> {
    HANDLES.with(|m| match m.borrow_mut().get_mut(&id) {
        Some(h) => f(h).map_err(|e| format!("{}: {}", name, e)),
        None => Err(format!("{}: no open connection, listener or socket with id {}", name, id)),
    })
}

fn port(v: &SVal, name: &str) -> Result<u16, String> {
    let p = int(v, name)?;
    u16::try_from(p).map_err(|_| format!("{}: port {} is not between 0 and 65535", name, p))
}

// ------------------------------------------------------------------ https

fn curl(args: &[&str], name: &str) -> Result<String, String> {
    curl_with_input(args, "", name)
}

fn curl_with_input(args: &[&str], input: &str, name: &str) -> Result<String, String> {
    let mut child = std::process::Command::new("curl")
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: curl is needed for https and was not found ({})", name, e))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| format!("{}: {}", name, e))?;
    let body = String::from_utf8_lossy(&out.stdout).to_string();
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!("{}: {}{}", name, if err.is_empty() { "request failed".to_string() } else { err }, if body.is_empty() { String::new() } else { format!(" ({})", body.chars().take(200).collect::<String>()) }));
    }
    Ok(body)
}
