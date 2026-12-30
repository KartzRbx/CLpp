//! Standard modules shared by the interpreter (`clpp-boot`) and the VM
//! (`clpp-vm`): `@clpp.math`, `@clpp.text`, `@clpp.table`, `@clpp.fs`, and the
//! sized numeric types (`i8` … `u64`, `f16`, `f32`, `f64`).
//!
//! Each runtime converts its values to `SVal`, calls `call`, and converts the
//! result back. Objects and enums travel as `Other`, so their identity is kept.

#[path = "stdlib_more.rs"]
mod more;
#[allow(unused_imports)] // set by clpp-boot, not by clpp-vm
pub use more::{EMPTY_LITERALS, FLOAT_SITES};
#[path = "machine.rs"]
mod machine;
#[path = "notify.rs"]
mod notify;

use std::cell::Cell;

#[derive(Clone, Debug)]
pub enum SVal {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<SVal>),
    Map(Vec<(SVal, SVal)>),
    /// A runtime value this module does not look into: (id, display text).
    Other(usize, String),
}

impl SVal {
    pub fn type_name(&self) -> &'static str {
        match self {
            SVal::Null => "null",
            SVal::Bool(_) => "bool",
            SVal::Int(_) => "number",
            SVal::Float(_) => "float",
            SVal::Str(_) => "string",
            SVal::List(_) => "array",
            SVal::Map(_) => "dictionary",
            SVal::Other(..) => "value",
        }
    }

    pub fn text(&self) -> String {
        match self {
            SVal::Null => "null".into(),
            SVal::Bool(b) => b.to_string(),
            SVal::Int(i) => i.to_string(),
            SVal::Float(f) => {
                if f.is_finite() && f.fract() == 0.0 && f.abs() < 1e16 {
                    format!("{:.1}", f)
                } else {
                    format!("{}", f)
                }
            }
            SVal::Str(s) => s.clone(),
            SVal::List(items) => format!("{{{}}}", items.iter().map(SVal::text).collect::<Vec<_>>().join(", ")),
            SVal::Map(entries) => format!(
                "{{{}}}",
                entries.iter().map(|(k, v)| format!("[{}] = {}", k.text(), v.text())).collect::<Vec<_>>().join(", ")
            ),
            SVal::Other(_, t) => t.clone(),
        }
    }
}

pub fn same(a: &SVal, b: &SVal) -> bool {
    match (a, b) {
        (SVal::Null, SVal::Null) => true,
        (SVal::Bool(x), SVal::Bool(y)) => x == y,
        (SVal::Int(x), SVal::Int(y)) => x == y,
        (SVal::Float(x), SVal::Float(y)) => x == y,
        (SVal::Int(x), SVal::Float(y)) | (SVal::Float(y), SVal::Int(x)) => *x as f64 == *y,
        (SVal::Str(x), SVal::Str(y)) => x == y,
        (SVal::Other(x, _), SVal::Other(y, _)) => x == y,
        _ => false,
    }
}

// ==================================================================== catalog

/// (module, member, signature, description). Members with no parentheses in
/// the signature are constants.
pub const CATALOG: &[(&str, &str, &str, &str)] = &[
    ("math", "pi", "float Math.pi", "π ≈ 3.14159."),
    ("math", "tau", "float Math.tau", "2π ≈ 6.28318."),
    ("math", "e", "float Math.e", "Euler's number ≈ 2.71828."),
    ("math", "huge", "float Math.huge", "Positive infinity: larger than any number."),
    ("math", "nan", "float Math.nan", "Not a number."),
    ("math", "epsilon", "float Math.epsilon", "Smallest difference between 1.0 and the next float."),
    ("math", "maxInt", "number Math.maxInt", "Largest number: 9223372036854775807."),
    ("math", "minInt", "number Math.minInt", "Smallest number: -9223372036854775808."),
    ("math", "abs", "T Math.abs(T x)", "Absolute value; keeps number or float."),
    ("math", "sign", "number Math.sign(float x)", "-1, 0 or 1."),
    ("math", "floor", "number Math.floor(float x)", "Largest integer ≤ x."),
    ("math", "ceil", "number Math.ceil(float x)", "Smallest integer ≥ x."),
    ("math", "round", "number Math.round(float x)", "Nearest integer; halves round away from zero."),
    ("math", "trunc", "number Math.trunc(float x)", "Integer part, toward zero."),
    ("math", "fract", "float Math.fract(float x)", "x minus its integer part."),
    ("math", "sqrt", "float Math.sqrt(float x)", "Square root."),
    ("math", "cbrt", "float Math.cbrt(float x)", "Cube root."),
    ("math", "pow", "float Math.pow(float base, float exponent)", "base raised to exponent; exact for number base and non-negative number exponent."),
    ("math", "exp", "float Math.exp(float x)", "e raised to x."),
    ("math", "log", "float Math.log(float x)", "Natural logarithm."),
    ("math", "log2", "float Math.log2(float x)", "Base-2 logarithm."),
    ("math", "log10", "float Math.log10(float x)", "Base-10 logarithm."),
    ("math", "sin", "float Math.sin(float radians)", "Sine."),
    ("math", "cos", "float Math.cos(float radians)", "Cosine."),
    ("math", "tan", "float Math.tan(float radians)", "Tangent."),
    ("math", "asin", "float Math.asin(float x)", "Arc sine, in radians."),
    ("math", "acos", "float Math.acos(float x)", "Arc cosine, in radians."),
    ("math", "atan", "float Math.atan(float x)", "Arc tangent, in radians."),
    ("math", "atan2", "float Math.atan2(float y, float x)", "Angle of the point (x, y), in radians."),
    ("math", "sinh", "float Math.sinh(float x)", "Hyperbolic sine."),
    ("math", "cosh", "float Math.cosh(float x)", "Hyperbolic cosine."),
    ("math", "tanh", "float Math.tanh(float x)", "Hyperbolic tangent."),
    ("math", "hypot", "float Math.hypot(float x, float y)", "sqrt(x² + y²) without overflow."),
    ("math", "min", "T Math.min(T a, T b)", "Smaller of two numbers."),
    ("math", "max", "T Math.max(T a, T b)", "Larger of two numbers."),
    ("math", "clamp", "T Math.clamp(T x, T low, T high)", "x limited to [low, high]."),
    ("math", "lerp", "float Math.lerp(float a, float b, float t)", "a + (b - a) * t."),
    ("math", "deg", "float Math.deg(float radians)", "Radians to degrees."),
    ("math", "rad", "float Math.rad(float degrees)", "Degrees to radians."),
    ("math", "isNan", "bool Math.isNan(float x)", "True for NaN."),
    ("math", "isInf", "bool Math.isInf(float x)", "True for ±infinity."),
    ("math", "random", "float Math.random()", "Random float in [0, 1)."),
    ("math", "randomInt", "number Math.randomInt(number low, number high)", "Random integer in [low, high], both included."),
    ("math", "seed", "void Math.seed(number value)", "Makes random numbers repeatable."),
    ("text", "trim", "string Text.trim(string s)", "Removes spaces at both ends."),
    ("text", "trimStart", "string Text.trimStart(string s)", "Removes spaces at the start."),
    ("text", "trimEnd", "string Text.trimEnd(string s)", "Removes spaces at the end."),
    ("text", "lower", "string Text.lower(string s)", "Lowercase."),
    ("text", "upper", "string Text.upper(string s)", "Uppercase."),
    ("text", "contains", "bool Text.contains(string s, string part)", "True when part occurs in s."),
    ("text", "startsWith", "bool Text.startsWith(string s, string prefix)", "True when s begins with prefix."),
    ("text", "endsWith", "bool Text.endsWith(string s, string suffix)", "True when s ends with suffix."),
    ("text", "indexOf", "number Text.indexOf(string s, string part)", "Character index of the first match, or -1."),
    ("text", "lastIndexOf", "number Text.lastIndexOf(string s, string part)", "Character index of the last match, or -1."),
    ("text", "count", "number Text.count(string s, string part)", "Number of non-overlapping matches."),
    ("text", "replace", "string Text.replace(string s, string from, string to)", "Replaces every match."),
    ("text", "split", "array<string> Text.split(string s, string separator)", "Splits on a separator; \"\" splits into characters."),
    ("text", "join", "string Text.join(array<string> items, string separator)", "Joins values with a separator."),
    ("text", "repeat", "string Text.repeat(string s, number times)", "s repeated."),
    ("text", "reverse", "string Text.reverse(string s)", "Characters in reverse order."),
    ("text", "chars", "array<string> Text.chars(string s)", "One string per character."),
    ("text", "code", "number Text.code(string character)", "Unicode code point of the first character."),
    ("text", "fromCode", "string Text.fromCode(number code)", "Character for a Unicode code point."),
    ("text", "padLeft", "string Text.padLeft(string s, number width, string fill)", "Pads at the start up to width characters."),
    ("text", "padRight", "string Text.padRight(string s, number width, string fill)", "Pads at the end up to width characters."),
    ("text", "toNumber", "number Text.toNumber(string s)", "Parses \"42\", \"-3\", \"0xFF\" or \"2.5\"; errors on anything else."),
    ("text", "isNumber", "bool Text.isNumber(string s)", "True when Text.toNumber would succeed."),
    ("text", "format", "string Text.format(string template, any... values)", "Replaces each {} with the next value: Text.format(\"{} has {} hp\", name, hp)."),
    ("table", "keys", "array<K> Table.keys(dictionary<K, V> d)", "Keys in insertion order."),
    ("table", "values", "array<V> Table.values(dictionary<K, V> d)", "Values in insertion order."),
    ("table", "has", "bool Table.has(dictionary<K, V> d, K key)", "True when the key exists."),
    ("table", "get", "V Table.get(dictionary<K, V> d, K key, V fallback)", "Value for key, or fallback when missing."),
    ("table", "merge", "dictionary<K, V> Table.merge(dictionary<K, V> a, dictionary<K, V> b)", "New dictionary; b wins on equal keys."),
    ("table", "copy", "T Table.copy(T collection)", "Shallow copy of an array or dictionary."),
    ("table", "reverse", "array<T> Table.reverse(array<T> items)", "New array in reverse order."),
    ("table", "sorted", "array<T> Table.sorted(array<T> items)", "New sorted array (numbers or strings)."),
    ("table", "contains", "bool Table.contains(array<T> items, T value)", "True when value is an element."),
    ("table", "indexOf", "number Table.indexOf(array<T> items, T value)", "Index of value, or -1."),
    ("table", "count", "number Table.count(array<T> items, T value)", "How many elements equal value."),
    ("table", "slice", "array<T> Table.slice(array<T> items, number start, number end)", "Elements from start up to end (excluded); bounds are clamped."),
    ("table", "concat", "array<T> Table.concat(array<T> a, array<T> b)", "New array with a then b."),
    ("table", "unique", "array<T> Table.unique(array<T> items)", "New array without repeated values."),
    ("table", "range", "array<number> Table.range(number start, number end)", "start, start + 1, … end - 1."),
    ("table", "fill", "array<T> Table.fill(number count, T value)", "count copies of value."),
    ("table", "sum", "number Table.sum(array<number> items)", "Sum of the elements."),
    ("table", "min", "number Table.min(array<number> items)", "Smallest element."),
    ("table", "max", "number Table.max(array<number> items)", "Largest element."),
    ("table", "isEmpty", "bool Table.isEmpty(T collection)", "True when the array or dictionary has no elements."),
    ("time", "now", "float Time.now()", "Seconds since 1970-01-01 UTC, with fractions."),
    ("time", "millis", "number Time.millis()", "Milliseconds since 1970-01-01 UTC."),
    ("time", "clock", "float Time.clock()", "Seconds since the program started; use it to measure durations."),
    ("time", "sleep", "void Time.sleep(number milliseconds)", "Pauses the program."),
    ("time", "date", "dictionary<string, number> Time.date(float seconds)", "UTC date parts of a time: year, month, day, hour, minute, second, weekday (0 = Sunday)."),
    ("time", "format", "string Time.format(float seconds)", "UTC time as \"YYYY-MM-DD hh:mm:ss\"."),
    ("json", "parse", "T Json.parse(string text)", "Reads JSON: objects become dictionaries, arrays become arrays, numbers become number or float."),
    ("json", "stringify", "string Json.stringify(T value)", "Writes a value as compact JSON."),
    ("json", "pretty", "string Json.pretty(T value)", "Writes a value as indented JSON."),
    ("fs", "read", "string Fs.read(string path)", "Reads a whole file as text. Paths are relative to the working directory; '..' is not allowed."),
    ("fs", "write", "void Fs.write(string path, string text)", "Writes text to a file, replacing it. '..' is not allowed."),
    ("fs", "exists", "bool Fs.exists(string path)", "True when the file or folder exists."),
    // ---------------------------------------------------------------- env
    ("env", "get", "string Env.get(string name)", "The environment variable's value, or \"\" when it is not set."),
    ("env", "has", "bool Env.has(string name)", "True when the environment variable is set."),
    ("env", "set", "void Env.set(string name, string value)", "Sets an environment variable for this program and the programs it starts."),
    ("env", "all", "dictionary<string, string> Env.all()", "Every environment variable."),
    // ---------------------------------------------------------------- path
    ("path", "separator", "string Path.separator", "The separator CL++ writes in paths: always \"/\" (Windows accepts it too)."),
    ("path", "join", "string Path.join(string a, string b)", "Joins two path parts with one separator."),
    ("path", "dir", "string Path.dir(string path)", "The folder part: \"a/b/c.txt\" gives \"a/b\"."),
    ("path", "name", "string Path.name(string path)", "The last part: \"a/b/c.txt\" gives \"c.txt\"."),
    ("path", "stem", "string Path.stem(string path)", "The last part without its extension: \"c\"."),
    ("path", "extension", "string Path.extension(string path)", "The extension without the dot: \"txt\" (\"\" when there is none)."),
    ("path", "normalize", "string Path.normalize(string path)", "Removes \".\", resolves \"..\" and uses \"/\"."),
    ("path", "isAbsolute", "bool Path.isAbsolute(string path)", "True for \"/x\", \"C:/x\" and \"C:\\\\x\"."),
    // ---------------------------------------------------------------- process
    ("process", "run", "string Process.run(string program, array<string> args)", "Runs a program and returns what it printed. An exit code other than 0 is an error with what it printed to stderr."),
    ("process", "status", "number Process.status(string program, array<string> args)", "Runs a program and returns its exit code (its output is discarded)."),
    ("process", "exit", "void Process.exit(number code)", "Ends this program now with the exit code."),
    ("process", "pid", "number Process.pid()", "This program's process id."),
    ("process", "cwd", "string Process.cwd()", "The working directory (with \"/\" separators)."),
    // ---------------------------------------------------------------- sys
    ("sys", "os", "string Sys.os()", "\"windows\", \"linux\", \"macos\", ..."),
    ("sys", "arch", "string Sys.arch()", "\"x86_64\", \"aarch64\", ..."),
    ("sys", "cpuCount", "number Sys.cpuCount()", "How many CPU threads the machine offers."),
    ("sys", "hostname", "string Sys.hostname()", "The machine's name (\"\" when unknown)."),
    ("sys", "user", "string Sys.user()", "The user running the program (\"\" when unknown)."),
    ("sys", "home", "string Sys.home()", "The user's home folder (\"\" when unknown)."),
    ("sys", "tempDir", "string Sys.tempDir()", "A folder for temporary files."),
    ("sys", "comptime", "string Sys.comptime(string program)", "Used by the compiler for `comptime`: runs bytecode whose __main stores a value in the global __comptime and gives the instructions that load it (LOADI r0 42; an array is built and frozen, one instruction per line), or an error."),
    ("sys", "emptyLiterals", "string Sys.emptyLiterals(string path)", "Used by the compiler: one character per `{}` of a CL++ file, in order: \"d\" where the types around it expect a dictionary, \"a\" elsewhere."),
    ("sys", "floatSites", "string Sys.floatSites(string path)", "Used by the compiler: one character per place of a CL++ file that puts a value in a collection or an enum field, in order: \"f\" where a whole number becomes a float, \"-\" elsewhere."),
    ("sys", "newline", "string Sys.newline", "The line ending of this system: \"\\r\\n\" on Windows, \"\\n\" elsewhere."),
    ("sys", "cpuName", "string Sys.cpuName()", "The processor's model name (\"\" when unknown)."),
    ("sys", "cpuFrequency", "number Sys.cpuFrequency()", "The processor's speed in MHz (-1 when unknown)."),
    ("sys", "cpuUsage", "float Sys.cpuUsage()", "How busy the whole CPU was since the previous call, 0 to 100. The first call measures over about 0.1 s."),
    ("sys", "coreUsage", "array<float> Sys.coreUsage()", "The same, for each core (thread) of the CPU."),
    ("sys", "memory", "dictionary<string, number> Sys.memory()", "Memory in bytes: total, used, available, swapTotal, swapUsed."),
    ("sys", "uptime", "number Sys.uptime()", "Seconds since the machine started."),
    ("sys", "disks", "array<dictionary<string, any>> Sys.disks()", "One record per disk: name, mount, kind (\"fixed\", \"removable\", \"network\", ...), fileSystem, total, used, available (bytes)."),
    ("sys", "network", "array<dictionary<string, any>> Sys.network()", "One record per network adapter that is up: name, description, received and sent (bytes per second since the previous call), totalReceived, totalSent, speed (bits per second, -1 when unknown)."),
    ("sys", "processes", "array<dictionary<string, any>> Sys.processes()", "One record per running process: pid, parent, name, cpu (percent of the whole machine since the previous call), memory (bytes), threads."),
    ("sys", "gpus", "array<dictionary<string, any>> Sys.gpus()", "One record per graphics card: name, temperature (°C), usage (%), memoryUsed, memoryTotal (bytes), power (watts), fan (%). -1 when the card does not report a value."),
    ("sys", "temperatures", "array<dictionary<string, any>> Sys.temperatures()", "Sensors with a temperature: label, celsius. Graphics cards everywhere; CPU and board sensors on Linux."),
    // ---------------------------------------------------------------- notify
    ("notify", "send", "void Notify.send(string title, string message)", "Shows a notification card in the corner of the screen (Windows toast, Linux notify-send, macOS Notification Center) and returns at once."),
    ("notify", "alert", "void Notify.alert(string title, string message)", "Opens a small window with an OK button and waits for it."),
    ("notify", "ask", "bool Notify.ask(string title, string question)", "Opens a window with Yes and No; true when Yes was clicked."),
    ("notify", "beep", "void Notify.beep()", "Plays the system notification sound."),
    // ---------------------------------------------------------------- io
    ("io", "write", "void Io.write(string text)", "Writes text to the output without a line break."),
    ("io", "writeError", "void Io.writeError(string text)", "Writes text to the error output without a line break."),
    ("io", "readLine", "string Io.readLine()", "Reads one line from the input, without its line break (\"\" at the end of the input)."),
    ("io", "readAll", "string Io.readAll()", "Reads the whole input (for pipes: other | clpp-boot tool.clp)."),
    ("io", "prompt", "string Io.prompt(string question)", "Writes the question and reads the answer line."),
    ("io", "isTerminal", "bool Io.isTerminal()", "True when the input is a person at a terminal, false for a pipe or a file."),
    // ---------------------------------------------------------------- url
    ("url", "encode", "string Url.encode(string text)", "Percent-encodes text for a URL part: spaces, &, = and non-ASCII letters become %XX."),
    ("url", "decode", "string Url.decode(string text)", "Undoes Url.encode (+ also becomes a space)."),
    ("url", "parse", "dictionary<string, string> Url.parse(string url)", "The parts: scheme, user, host, port, path, query, fragment (\"\" when missing)."),
    ("url", "parseQuery", "dictionary<string, string> Url.parseQuery(string query)", "\"a=1&b=two\" as a dictionary, decoded."),
    ("url", "query", "string Url.query(dictionary<string, string> values)", "A dictionary as \"a=1&b=two\", encoded."),
    // ---------------------------------------------------------------- regex
    ("regex", "test", "bool Regex.test(string pattern, string text)", "True when the pattern matches somewhere in the text."),
    ("regex", "find", "string Regex.find(string pattern, string text)", "The first match (\"\" when none)."),
    ("regex", "findAll", "array<string> Regex.findAll(string pattern, string text)", "Every match, left to right, without overlaps."),
    ("regex", "groups", "array<string> Regex.groups(string pattern, string text)", "The first match and its ( ) groups: [whole, group1, group2, ...]; empty when nothing matches."),
    ("regex", "replace", "string Regex.replace(string pattern, string text, string with)", "Replaces every match; $0 is the match and $1..$9 its groups."),
    ("regex", "split", "array<string> Regex.split(string pattern, string text)", "Splits the text where the pattern matches."),
    ("regex", "escape", "string Regex.escape(string text)", "The text with every special character escaped, to match it literally."),
    // ---------------------------------------------------------------- crypto
    ("crypto", "sha256", "string Crypto.sha256(string text)", "SHA-256 of the text (UTF-8) as 64 hex digits."),
    ("crypto", "hmacSha256", "string Crypto.hmacSha256(string key, string text)", "HMAC-SHA-256 signature as hex, as many web APIs ask for."),
    ("crypto", "hash", "number Crypto.hash(string text)", "A fast 64-bit hash (FNV-1a) for buckets and change detection; not for security."),
    ("crypto", "uuid", "string Crypto.uuid()", "A random UUID (version 4)."),
    ("crypto", "randomHex", "string Crypto.randomHex(number bytes)", "bytes random bytes as hex, from the system's random source."),
    // ---------------------------------------------------------------- random
    ("random", "seed", "void Random.seed(number value)", "Makes the following numbers repeat for the same seed."),
    ("random", "int", "number Random.int(number low, number high)", "A whole number from low to high, both included."),
    ("random", "float", "float Random.float()", "A float from 0 (included) to 1 (not included)."),
    ("random", "chance", "bool Random.chance(float probability)", "True with the given probability: Random.chance(0.25) is true about one time in four."),
    ("random", "choice", "T Random.choice(array<T> items)", "One item of a non-empty array."),
    ("random", "shuffle", "array<T> Random.shuffle(array<T> items)", "A shuffled copy of the array."),
    // ---------------------------------------------------------------- encoding
    ("encoding", "base64", "string Encoding.base64(string text)", "Base64 of the text (UTF-8)."),
    ("encoding", "fromBase64", "string Encoding.fromBase64(string encoded)", "Decodes Base64 back to text."),
    ("encoding", "hex", "string Encoding.hex(string text)", "Each byte of the text (UTF-8) as two hex digits."),
    ("encoding", "fromHex", "string Encoding.fromHex(string encoded)", "Decodes hex digits back to text."),
    ("encoding", "csv", "array<array<string>> Encoding.csv(string text)", "Rows of a CSV text; quoted fields may hold commas, quotes (\"\") and line breaks."),
    ("encoding", "toCsv", "string Encoding.toCsv(array<array<string>> rows)", "Rows as CSV text, quoting fields that need it."),
    ("encoding", "toml", "T Encoding.toml(string text)", "A TOML document as a dictionary: key = value, [tables], [nested.tables], strings, numbers, bools and arrays."),
    ("encoding", "yaml", "T Encoding.yaml(string text)", "A YAML document (block style: key: value, nested indentation, - lists, scalars) as dictionaries and arrays."),
    ("encoding", "escapeXml", "string Encoding.escapeXml(string text)", "Escapes & < > \" ' for XML and HTML."),
    ("encoding", "unescapeXml", "string Encoding.unescapeXml(string text)", "Undoes escapeXml (and &#NN; codes)."),
    // ---------------------------------------------------------------- semver
    ("semver", "valid", "bool Semver.valid(string version)", "True for MAJOR.MINOR.PATCH with an optional -prerelease and +build."),
    ("semver", "parse", "dictionary<string, string> Semver.parse(string version)", "The parts: major, minor, patch, pre, build (as text)."),
    ("semver", "compare", "number Semver.compare(string a, string b)", "-1, 0 or 1; a prerelease comes before its release (1.0.0-beta < 1.0.0)."),
    ("semver", "satisfies", "bool Semver.satisfies(string version, string range)", "Ranges: 1.2.3, >=1.2, <2.0.0, ^1.2.3, ~1.2, 1.x, combined with spaces (and) and || (or)."),
    ("semver", "bump", "string Semver.bump(string version, string part)", "The next \"major\", \"minor\" or \"patch\" version."),
    // ---------------------------------------------------------------- net
    ("net", "connect", "number Net.connect(string host, number port)", "Opens a TCP connection and returns its id."),
    ("net", "listen", "number Net.listen(string host, number port)", "Waits for TCP connections on host:port (port 0 picks a free one) and returns the listener's id."),
    ("net", "accept", "number Net.accept(number listener)", "Waits for the next connection on a listener and returns its id."),
    ("net", "send", "void Net.send(number connection, string text)", "Sends text on a TCP connection."),
    ("net", "receive", "string Net.receive(number connection, number maxBytes)", "Waits for data (up to maxBytes); \"\" when the other side closed."),
    ("net", "udpOpen", "number Net.udpOpen(string host, number port)", "Opens a UDP socket on host:port (port 0 picks a free one)."),
    ("net", "udpSend", "void Net.udpSend(number socket, string host, number port, string text)", "Sends one UDP message."),
    ("net", "udpReceive", "string Net.udpReceive(number socket, number maxBytes)", "Waits for one UDP message."),
    ("net", "localPort", "number Net.localPort(number id)", "The port a listener or socket uses (useful after port 0)."),
    ("net", "timeout", "void Net.timeout(number id, number milliseconds)", "How long receive/accept may wait before it is an error (0 waits forever)."),
    ("net", "close", "void Net.close(number id)", "Closes a connection, listener or socket."),
    // ---------------------------------------------------------------- https
    ("https", "get", "string Https.get(string url)", "Downloads a URL and returns the body. A status of 400 or more is an error. Uses the system's curl."),
    ("https", "post", "string Https.post(string url, string contentType, string body)", "Sends body with POST and returns the response body."),
    ("https", "status", "number Https.status(string url)", "The HTTP status code of a GET (0 when there was no answer)."),
    ("https", "download", "void Https.download(string url, string path)", "Saves a URL to a file."),
];

/// `sort(items, before)`: a merge sort that asks `before(a, b)` whether a goes
/// first. Items that tie keep their order, and a function that contradicts
/// itself gives some order instead of an error (Rust's `sort_by` may panic).
pub fn sort_with<T: Clone, E>(items: &[T], before: &mut impl FnMut(&T, &T) -> Result<bool, E>) -> Result<Vec<T>, E> {
    let mut from = items.to_vec();
    let mut width = 1;
    while width < from.len() {
        let mut to = Vec::with_capacity(from.len());
        for pair in from.chunks(width * 2) {
            let (left, right) = pair.split_at(width.min(pair.len()));
            let (mut l, mut r) = (0, 0);
            while l < left.len() && r < right.len() {
                if before(&right[r], &left[l])? {
                    to.push(right[r].clone());
                    r += 1;
                } else {
                    to.push(left[l].clone());
                    l += 1;
                }
            }
            to.extend_from_slice(&left[l..]);
            to.extend_from_slice(&right[r..]);
        }
        from = to;
        width *= 2;
    }
    Ok(from)
}

/// Module key for `@clpp.<key>`, and its default alias.
/// Order for sorting floats: like `<`, but NaN (which compares false with
/// everything) goes after every number so a sort is always complete.
pub fn sort_floats(x: f64, y: f64) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    match (x.is_nan(), y.is_nan()) {
        (true, true) => Equal,
        (true, false) => Greater,
        (false, true) => Less,
        _ => x.partial_cmp(&y).unwrap_or(Equal),
    }
}

thread_local! {
    /// Where post/warn/Io.write go when not to the console: (text, is_error).
    static OUTPUT: std::cell::RefCell<Option<Box<dyn Fn(&str, bool)>>> = std::cell::RefCell::new(None);
}

/// Sends program output to `sink` instead of stdout/stderr (the debugger).
pub fn redirect_output(sink: Option<Box<dyn Fn(&str, bool)>>) {
    OUTPUT.with(|o| *o.borrow_mut() = sink);
}

/// Program output: to the console, or where `redirect_output` said.
pub fn write_out(text: &str, error: bool) {
    let sent = OUTPUT.with(|o| match &*o.borrow() {
        Some(sink) => {
            sink(text, error);
            true
        }
        None => false,
    });
    if sent {
        return;
    }
    use std::io::Write;
    if error {
        eprint!("{}", text);
        let _ = std::io::stderr().flush();
    } else {
        print!("{}", text);
    }
}

/// The error of a failed `assertEqual`: expected and got, one per line.
/// For text with several lines, the first line that differs.
pub fn assert_equal_message(expected: &str, actual: &str) -> String {
    let e: Vec<&str> = expected.split('\n').collect();
    let a: Vec<&str> = actual.split('\n').collect();
    if e.len() == 1 && a.len() == 1 {
        return format!("assertEqual failed\n  expected: {}\n  got:      {}", expected, actual);
    }
    // Text over several lines: compare the lines themselves, without the quotes.
    let unquote = |t: &str| t.strip_prefix('"').and_then(|t| t.strip_suffix('"')).map(str::to_string).unwrap_or_else(|| t.to_string());
    let (expected, actual) = (unquote(expected), unquote(actual));
    let e: Vec<&str> = expected.split('\n').collect();
    let a: Vec<&str> = actual.split('\n').collect();
    let at = e.iter().zip(a.iter()).position(|(x, y)| x != y).unwrap_or(e.len().min(a.len()));
    format!(
        "assertEqual failed at line {} of {}\n  expected: {}\n  got:      {}",
        at + 1,
        e.len().max(a.len()),
        e.get(at).copied().unwrap_or("<no more lines>"),
        a.get(at).copied().unwrap_or("<no more lines>")
    )
}

/// Every standard module, as written in `link`.
pub const MODULES: &[&str] = &[
    "@clpp.math", "@clpp.text", "@clpp.table", "@clpp.fs", "@clpp.time", "@clpp.json", "@clpp.env", "@clpp.path", "@clpp.process",
    "@clpp.sys", "@clpp.io", "@clpp.url", "@clpp.regex", "@clpp.crypto", "@clpp.random", "@clpp.encoding", "@clpp.semver", "@clpp.net",
    "@clpp.https", "@clpp.notify",
];

/// Standard modules written in CL++ (files in the `std/` folder), with the
/// name a `link` gets when it has no `as`.
pub const STD_MODULES: &[(&str, &str)] = &[("@clpp.vec", "Vec"), ("@clpp.collections", "Collections"), ("@clpp.tasks", "Tasks")];

// ------------------------------------------------------------ virtual files

thread_local! {
    /// When set (the browser playground), every file the interpreter reads or
    /// writes lives here, keyed by a clean absolute path such as "/std/vec.clp".
    static VIRTUAL: std::cell::RefCell<Option<std::collections::HashMap<String, String>>> = const { std::cell::RefCell::new(None) };
}

/// Turns on (or off, with None) the in-memory file system.
pub fn set_virtual_files(files: Option<std::collections::HashMap<String, String>>) {
    VIRTUAL.with(|v| *v.borrow_mut() = files);
}

fn virtual_on() -> bool {
    VIRTUAL.with(|v| v.borrow().is_some())
}

/// "/a/./b/../c.clp" -> "/a/c.clp", with forward slashes.
fn virtual_key(path: &std::path::Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    for part in path.to_string_lossy().replace('\\', "/").split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p.to_string()),
        }
    }
    format!("/{}", parts.join("/"))
}

/// Reads a file from disk, or from the virtual files when they are on.
pub fn read_file(path: &std::path::Path) -> std::io::Result<String> {
    if !virtual_on() {
        return std::fs::read_to_string(path);
    }
    let key = virtual_key(path);
    VIRTUAL.with(|v| v.borrow().as_ref().and_then(|files| files.get(&key).cloned()))
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no such file"))
}

/// Writes a file to disk, or to the virtual files when they are on.
pub fn write_file(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    if !virtual_on() {
        return std::fs::write(path, text);
    }
    let key = virtual_key(path);
    VIRTUAL.with(|v| {
        if let Some(files) = v.borrow_mut().as_mut() {
            files.insert(key, text.to_string());
        }
    });
    Ok(())
}

/// The one name of a file (`std::fs::canonicalize`, or the clean virtual path).
pub fn canonical_path(path: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    if !virtual_on() {
        return std::fs::canonicalize(path);
    }
    read_file(path)?;
    Ok(std::path::PathBuf::from(virtual_key(path)))
}

fn is_file(path: &std::path::Path) -> bool {
    if virtual_on() {
        read_file(path).is_ok()
    } else {
        path.is_file()
    }
}

// ------------------------------------------------------------ time

#[cfg(target_arch = "wasm32")]
mod host {
    #[link(wasm_import_module = "env")]
    extern "C" {
        /// Milliseconds since 1970 (`Date.now()`).
        pub fn clpp_now() -> f64;
    }
}

/// Milliseconds since 1970 (the browser's clock on WebAssembly).
pub fn now_millis() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        unsafe { host::clpp_now() }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
    }
}

/// The `std/` folder: `CLPP_STD`, or the first `std/` found going up from the
/// executable (so `bootstrap/target/release/clpp-boot` finds the repo's).
pub fn std_dir() -> Option<std::path::PathBuf> {
    if virtual_on() {
        return Some(std::path::PathBuf::from("/std"));
    }
    if let Ok(dir) = std::env::var("CLPP_STD") {
        let dir = std::path::PathBuf::from(dir);
        if dir.is_dir() {
            return Some(dir);
        }
    }
    let exe = std::env::current_exe().ok()?;
    let mut at = exe.parent();
    while let Some(dir) = at {
        let candidate = dir.join("std");
        if candidate.join("vec.clp").is_file() {
            return Some(candidate);
        }
        at = dir.parent();
    }
    None
}

/// The file behind a standard module written in CL++, such as
/// `@clpp.vec` -> `<std>/vec.clp`.
pub fn std_file(link: &str) -> Option<std::path::PathBuf> {
    STD_MODULES.iter().find(|(name, _)| *name == link)?;
    let file = std_dir()?.join(format!("{}.clp", link.trim_start_matches("@clpp.")));
    if is_file(&file) {
        Some(file)
    } else {
        None
    }
}

/// Every standard link with the alias it gets without `as`: native modules
/// first, then the ones written in CL++.
pub fn all_links() -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&'static str, &'static str)> = MODULES.iter().filter_map(|l| module_alias(l).map(|(_, a)| (*l, a))).collect();
    out.extend(STD_MODULES.iter().copied());
    out
}

/// The alias a std module gets without `as`.
pub fn std_alias(link: &str) -> Option<&'static str> {
    STD_MODULES.iter().find(|(name, _)| *name == link).map(|(_, alias)| *alias)
}

pub fn module_alias(link: &str) -> Option<(&'static str, &'static str)> {
    match link {
        "@clpp.math" => Some(("math", "Math")),
        "@clpp.text" => Some(("text", "Text")),
        "@clpp.table" => Some(("table", "Table")),
        "@clpp.fs" => Some(("fs", "Fs")),
        "@clpp.time" => Some(("time", "Time")),
        "@clpp.json" => Some(("json", "Json")),
        "@clpp.env" => Some(("env", "Env")),
        "@clpp.path" => Some(("path", "Path")),
        "@clpp.process" => Some(("process", "Process")),
        "@clpp.sys" => Some(("sys", "Sys")),
        "@clpp.io" => Some(("io", "Io")),
        "@clpp.url" => Some(("url", "Url")),
        "@clpp.regex" => Some(("regex", "Regex")),
        "@clpp.crypto" => Some(("crypto", "Crypto")),
        "@clpp.random" => Some(("random", "Random")),
        "@clpp.encoding" => Some(("encoding", "Encoding")),
        "@clpp.semver" => Some(("semver", "Semver")),
        "@clpp.net" => Some(("net", "Net")),
        "@clpp.https" => Some(("https", "Https")),
        "@clpp.notify" => Some(("notify", "Notify")),
        _ => None,
    }
}

/// TOML text as maps and values (clpp.toml).
pub fn parse_toml(text: &str) -> Result<SVal, String> {
    more::toml_parse(text)
}

/// Every native function and constant as `module|name|signature`, one per
/// line: std/natives.txt, read by the checker written in CL++.
pub fn signature_lines() -> String {
    let mut out = String::from("# Generated by `clpp-boot signatures > std/natives.txt`: do not edit.\n");
    for (module, name, signature, _) in CATALOG.iter() {
        out.push_str(&format!("{}|{}|{}\n", module, name, signature));
    }
    out
}

#[cfg(test)]
mod signature_file_tests {
    #[test]
    fn std_natives_txt_matches_the_catalog() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("std").join("natives.txt");
        let written = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
        assert!(written == super::signature_lines(), "std/natives.txt is out of date: run clpp-boot signatures > std/natives.txt");
    }
}

pub fn members(module: &str) -> impl Iterator<Item = &'static (&'static str, &'static str, &'static str, &'static str)> + '_ {
    CATALOG.iter().filter(move |(m, ..)| *m == module)
}

pub fn is_constant(signature: &str) -> bool {
    !signature.contains('(')
}

/// Parameter count, or None for variadic members.
pub fn arity(signature: &str) -> Option<usize> {
    let inside = signature.split_once('(')?.1.trim_end_matches(')');
    if inside.contains("...") {
        return None;
    }
    if inside.trim().is_empty() {
        return Some(0);
    }
    // Commas inside type arguments (dictionary<K, V>) do not separate parameters.
    let mut depth = 0;
    let mut count = 1;
    for c in inside.chars() {
        match c {
            '<' => depth += 1,
            '>' => depth -= 1,
            ',' if depth == 0 => count += 1,
            _ => {}
        }
    }
    Some(count)
}

// ==================================================================== calls

fn float(v: &SVal, what: &str) -> Result<f64, String> {
    match v {
        SVal::Int(i) => Ok(*i as f64),
        SVal::Float(f) => Ok(*f),
        other => Err(format!("{} needs a number, got {}", what, other.type_name())),
    }
}

fn int(v: &SVal, what: &str) -> Result<i64, String> {
    match v {
        SVal::Int(i) => Ok(*i),
        other => Err(format!("{} needs a whole number, got {}", what, other.type_name())),
    }
}

fn string<'a>(v: &'a SVal, what: &str) -> Result<&'a str, String> {
    match v {
        SVal::Str(s) => Ok(s),
        other => Err(format!("{} needs a string, got {}", what, other.type_name())),
    }
}

fn list<'a>(v: &'a SVal, what: &str) -> Result<&'a Vec<SVal>, String> {
    match v {
        SVal::List(l) => Ok(l),
        other => Err(format!("{} needs an array, got {}", what, other.type_name())),
    }
}

fn map<'a>(v: &'a SVal, what: &str) -> Result<&'a Vec<(SVal, SVal)>, String> {
    match v {
        SVal::Map(m) => Ok(m),
        other => Err(format!("{} needs a dictionary, got {}", what, other.type_name())),
    }
}

fn to_int(x: f64, what: &str) -> Result<SVal, String> {
    if !x.is_finite() || x >= 9.2e18 || x <= -9.2e18 {
        return Err(format!("{}: {} does not fit in a number", what, x));
    }
    Ok(SVal::Int(x as i64))
}

fn char_index(haystack: &str, byte: usize) -> i64 {
    haystack[..byte].chars().count() as i64
}

fn epoch() -> std::time::Duration {
    std::time::Duration::from_secs_f64(now_millis().max(0.0) / 1000.0)
}

/// UTC (year, month, day, hour, minute, second, weekday) of a Unix time.
fn civil(seconds: f64) -> (i64, i64, i64, i64, i64, i64, i64) {
    let total = seconds.floor() as i64;
    let days = total.div_euclid(86_400);
    let rest = total.rem_euclid(86_400);
    // Howard Hinnant's days-from-civil, inverted.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let weekday = (days + 4).rem_euclid(7);
    (year, month, day, rest / 3600, rest % 3600 / 60, rest % 60, weekday)
}

fn from_json(v: &crate::json::Json) -> SVal {
    use crate::json::Json;
    match v {
        Json::Null => SVal::Null,
        Json::Bool(b) => SVal::Bool(*b),
        Json::Num(n) => {
            if n.fract() == 0.0 && n.abs() < 9e15 {
                SVal::Int(*n as i64)
            } else {
                SVal::Float(*n)
            }
        }
        Json::Str(s) => SVal::Str(s.clone()),
        Json::Arr(items) => SVal::List(items.iter().map(from_json).collect()),
        Json::Obj(pairs) => SVal::Map(pairs.iter().map(|(k, v)| (SVal::Str(k.clone()), from_json(v))).collect()),
    }
}

fn to_json(v: &SVal, what: &str) -> Result<crate::json::Json, String> {
    use crate::json::Json;
    Ok(match v {
        SVal::Null => Json::Null,
        SVal::Bool(b) => Json::Bool(*b),
        SVal::Int(i) => Json::Num(*i as f64),
        SVal::Float(f) => {
            if !f.is_finite() {
                return Err(format!("{}: {} has no JSON form", what, f));
            }
            Json::Num(*f)
        }
        SVal::Str(s) => Json::Str(s.clone()),
        SVal::List(items) => Json::Arr(items.iter().map(|x| to_json(x, what)).collect::<Result<_, _>>()?),
        SVal::Map(entries) => Json::Obj(
            entries
                .iter()
                .map(|(k, x)| Ok((k.text(), to_json(x, what)?)))
                .collect::<Result<_, String>>()?,
        ),
        SVal::Other(_, text) => return Err(format!("{}: cannot write {} as JSON; convert it to a dictionary first", what, text)),
    })
}

fn pretty(v: &crate::json::Json, depth: usize, out: &mut String) {
    use crate::json::Json;
    let pad = |d: usize| "  ".repeat(d);
    match v {
        Json::Arr(items) if !items.is_empty() => {
            out.push_str("[\n");
            for (i, item) in items.iter().enumerate() {
                out.push_str(&pad(depth + 1));
                pretty(item, depth + 1, out);
                out.push_str(if i + 1 < items.len() { ",\n" } else { "\n" });
            }
            out.push_str(&pad(depth));
            out.push(']');
        }
        Json::Obj(pairs) if !pairs.is_empty() => {
            out.push_str("{\n");
            for (i, (k, item)) in pairs.iter().enumerate() {
                out.push_str(&pad(depth + 1));
                out.push_str(&Json::Str(k.clone()).to_text());
                out.push_str(": ");
                pretty(item, depth + 1, out);
                out.push_str(if i + 1 < pairs.len() { ",\n" } else { "\n" });
            }
            out.push_str(&pad(depth));
            out.push('}');
        }
        other => out.push_str(&other.to_text()),
    }
}

thread_local! {
    /// When the program started, in milliseconds (`Time.clock`).
    static START: f64 = now_millis();
    static RNG: Cell<u64> = Cell::new(((now_millis() * 1_000_000.0) as u64 ^ 0x9E37_79B9) | 1);
}

fn next_random() -> u64 {
    RNG.with(|r| {
        // xorshift64*
        let mut x = r.get();
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        r.set(x);
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    })
}

fn compare(a: &SVal, b: &SVal) -> Option<std::cmp::Ordering> {
    match (a, b) {
        (SVal::Int(x), SVal::Int(y)) => Some(x.cmp(y)),
        (SVal::Str(x), SVal::Str(y)) => Some(x.cmp(y)),
        _ => float(a, "").ok()?.partial_cmp(&float(b, "").ok()?),
    }
}

fn checked_path(path: &str, what: &str) -> Result<(), String> {
    if std::path::Path::new(path).components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return Err(format!("{}: '..' is not allowed in paths ('{}')", what, path));
    }
    Ok(())
}

/// Calls `module.member` (or reads a constant when `member` is one).
pub fn call(module: &str, member: &str, args: &[SVal]) -> Result<SVal, String> {
    let Some((_, _, signature, _)) = CATALOG.iter().find(|(m, n, ..)| *m == module && *n == member) else {
        return Err(format!("{} has no member '{}'", module, member));
    };
    let name = format!("{}.{}", module, member);
    if !is_constant(signature) {
        if let Some(n) = arity(signature) {
            if args.len() != n {
                return Err(format!("{} expects {} argument(s), got {}", signature, n, args.len()));
            }
        }
    }
    let a = |i: usize| &args[i];
    let f1 = |op: fn(f64) -> f64| -> Result<SVal, String> { Ok(SVal::Float(op(float(a(0), &name)?))) };
    Ok(match (module, member) {
        ("math", "pi") => SVal::Float(std::f64::consts::PI),
        ("math", "tau") => SVal::Float(std::f64::consts::TAU),
        ("math", "e") => SVal::Float(std::f64::consts::E),
        ("math", "huge") => SVal::Float(f64::INFINITY),
        ("math", "nan") => SVal::Float(f64::NAN),
        ("math", "epsilon") => SVal::Float(f64::EPSILON),
        ("math", "maxInt") => SVal::Int(i64::MAX),
        ("math", "minInt") => SVal::Int(i64::MIN),
        ("math", "abs") => match a(0) {
            SVal::Int(i) => SVal::Int(i.checked_abs().ok_or("Math.abs: result does not fit in a number")?),
            v => SVal::Float(float(v, &name)?.abs()),
        },
        ("math", "sign") => match a(0) {
            SVal::Int(i) => SVal::Int(i.signum()),
            v => {
                let x = float(v, &name)?;
                SVal::Int(if x > 0.0 { 1 } else if x < 0.0 { -1 } else { 0 })
            }
        },
        ("math", "floor") => to_int(float(a(0), &name)?.floor(), &name)?,
        ("math", "ceil") => to_int(float(a(0), &name)?.ceil(), &name)?,
        ("math", "round") => to_int(float(a(0), &name)?.round(), &name)?,
        ("math", "trunc") => to_int(float(a(0), &name)?.trunc(), &name)?,
        ("math", "fract") => {
            let x = float(a(0), &name)?;
            SVal::Float(x - x.trunc())
        }
        ("math", "sqrt") => {
            let x = float(a(0), &name)?;
            if x < 0.0 {
                return Err(format!("Math.sqrt of a negative number ({})", x));
            }
            SVal::Float(x.sqrt())
        }
        ("math", "cbrt") => f1(f64::cbrt)?,
        ("math", "pow") => match (a(0), a(1)) {
            (SVal::Int(b), SVal::Int(e)) if *e >= 0 && *e <= u32::MAX as i64 => {
                SVal::Int(b.checked_pow(*e as u32).ok_or("Math.pow: result does not fit in a number; use floats")?)
            }
            (b, e) => SVal::Float(float(b, &name)?.powf(float(e, &name)?)),
        },
        ("math", "exp") => f1(f64::exp)?,
        ("math", "log") => f1(f64::ln)?,
        ("math", "log2") => f1(f64::log2)?,
        ("math", "log10") => f1(f64::log10)?,
        ("math", "sin") => f1(f64::sin)?,
        ("math", "cos") => f1(f64::cos)?,
        ("math", "tan") => f1(f64::tan)?,
        ("math", "asin") => f1(f64::asin)?,
        ("math", "acos") => f1(f64::acos)?,
        ("math", "atan") => f1(f64::atan)?,
        ("math", "sinh") => f1(f64::sinh)?,
        ("math", "cosh") => f1(f64::cosh)?,
        ("math", "tanh") => f1(f64::tanh)?,
        ("math", "deg") => f1(f64::to_degrees)?,
        ("math", "rad") => f1(f64::to_radians)?,
        ("math", "atan2") => SVal::Float(float(a(0), &name)?.atan2(float(a(1), &name)?)),
        ("math", "hypot") => SVal::Float(float(a(0), &name)?.hypot(float(a(1), &name)?)),
        ("math", "min") | ("math", "max") => {
            let ord = compare(a(0), a(1)).ok_or(format!("{} needs two numbers", name))?;
            let first = (member == "min") == (ord != std::cmp::Ordering::Greater);
            if first { a(0).clone() } else { a(1).clone() }
        }
        ("math", "clamp") => {
            let (x, lo, hi) = (a(0), a(1), a(2));
            if compare(lo, hi) == Some(std::cmp::Ordering::Greater) {
                return Err("Math.clamp: low is greater than high".into());
            }
            if compare(x, lo) == Some(std::cmp::Ordering::Less) {
                lo.clone()
            } else if compare(x, hi) == Some(std::cmp::Ordering::Greater) {
                hi.clone()
            } else {
                float(x, &name).map(|_| x.clone())?
            }
        }
        ("math", "lerp") => {
            let (x, y, t) = (float(a(0), &name)?, float(a(1), &name)?, float(a(2), &name)?);
            SVal::Float(x + (y - x) * t)
        }
        ("math", "isNan") => SVal::Bool(float(a(0), &name)?.is_nan()),
        ("math", "isInf") => SVal::Bool(float(a(0), &name)?.is_infinite()),
        ("math", "random") => SVal::Float((next_random() >> 11) as f64 / (1u64 << 53) as f64),
        ("math", "randomInt") => {
            let (lo, hi) = (int(a(0), &name)?, int(a(1), &name)?);
            if lo > hi {
                return Err("Math.randomInt: low is greater than high".into());
            }
            let span = (hi as i128 - lo as i128 + 1) as u128;
            SVal::Int((lo as i128 + (next_random() as u128 % span) as i128) as i64)
        }
        ("math", "seed") => {
            let s = int(a(0), &name)? as u64;
            RNG.with(|r| r.set(s.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1));
            SVal::Null
        }

        ("text", "trim") => SVal::Str(string(a(0), &name)?.trim().to_string()),
        ("text", "trimStart") => SVal::Str(string(a(0), &name)?.trim_start().to_string()),
        ("text", "trimEnd") => SVal::Str(string(a(0), &name)?.trim_end().to_string()),
        ("text", "lower") => SVal::Str(string(a(0), &name)?.to_lowercase()),
        ("text", "upper") => SVal::Str(string(a(0), &name)?.to_uppercase()),
        ("text", "contains") => SVal::Bool(string(a(0), &name)?.contains(string(a(1), &name)?)),
        ("text", "startsWith") => SVal::Bool(string(a(0), &name)?.starts_with(string(a(1), &name)?)),
        ("text", "endsWith") => SVal::Bool(string(a(0), &name)?.ends_with(string(a(1), &name)?)),
        ("text", "indexOf") => {
            let s = string(a(0), &name)?;
            SVal::Int(s.find(string(a(1), &name)?).map(|b| char_index(s, b)).unwrap_or(-1))
        }
        ("text", "lastIndexOf") => {
            let s = string(a(0), &name)?;
            SVal::Int(s.rfind(string(a(1), &name)?).map(|b| char_index(s, b)).unwrap_or(-1))
        }
        ("text", "count") => {
            let part = string(a(1), &name)?;
            if part.is_empty() {
                return Err("Text.count: the part to count is empty".into());
            }
            SVal::Int(string(a(0), &name)?.matches(part).count() as i64)
        }
        ("text", "replace") => {
            let from = string(a(1), &name)?;
            if from.is_empty() {
                return Err("Text.replace: the text to replace is empty".into());
            }
            SVal::Str(string(a(0), &name)?.replace(from, string(a(2), &name)?))
        }
        ("text", "split") => {
            let (s, sep) = (string(a(0), &name)?, string(a(1), &name)?);
            if sep.is_empty() {
                SVal::List(s.chars().map(|c| SVal::Str(c.to_string())).collect())
            } else {
                SVal::List(s.split(sep).map(|p| SVal::Str(p.to_string())).collect())
            }
        }
        ("text", "join") => {
            let sep = string(a(1), &name)?;
            SVal::Str(list(a(0), &name)?.iter().map(SVal::text).collect::<Vec<_>>().join(sep))
        }
        ("text", "repeat") => {
            let n = int(a(1), &name)?;
            if n < 0 {
                return Err("Text.repeat: times must not be negative".into());
            }
            SVal::Str(string(a(0), &name)?.repeat(n as usize))
        }
        ("text", "reverse") => SVal::Str(string(a(0), &name)?.chars().rev().collect()),
        ("text", "chars") => SVal::List(string(a(0), &name)?.chars().map(|c| SVal::Str(c.to_string())).collect()),
        ("text", "code") => match string(a(0), &name)?.chars().next() {
            Some(c) => SVal::Int(c as i64),
            None => return Err("Text.code of an empty string".into()),
        },
        ("text", "fromCode") => {
            let n = int(a(0), &name)?;
            match u32::try_from(n).ok().and_then(char::from_u32) {
                Some(c) => SVal::Str(c.to_string()),
                None => return Err(format!("Text.fromCode: {} is not a Unicode character", n)),
            }
        }
        ("text", "padLeft") | ("text", "padRight") => {
            let (s, width, fill) = (string(a(0), &name)?, int(a(1), &name)?, string(a(2), &name)?);
            let fill_char = fill.chars().next().ok_or(format!("{}: fill must not be empty", name))?;
            let missing = (width.max(0) as usize).saturating_sub(s.chars().count());
            let pad: String = std::iter::repeat(fill_char).take(missing).collect();
            SVal::Str(if member == "padLeft" { pad + s } else { s.to_string() + &pad })
        }
        ("text", "toNumber") | ("text", "isNumber") => {
            let s = string(a(0), &name)?.trim();
            let clean: String = s.chars().filter(|c| *c != '_').collect();
            let (negative, digits) = match clean.strip_prefix('-') {
                Some(rest) => (true, rest.to_string()),
                None => (false, clean.clone()),
            };
            let parsed = if let Some(h) = digits.strip_prefix("0x").or(digits.strip_prefix("0X")) {
                i64::from_str_radix(h, 16).ok().map(SVal::Int)
            } else if let Some(b) = digits.strip_prefix("0b").or(digits.strip_prefix("0B")) {
                i64::from_str_radix(b, 2).ok().map(SVal::Int)
            } else if let Ok(i) = digits.parse::<i64>() {
                Some(SVal::Int(i))
            } else if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-')) {
                digits.parse::<f64>().ok().map(SVal::Float)
            } else {
                None
            };
            let parsed = parsed.map(|v| match (negative, v) {
                (true, SVal::Int(i)) => SVal::Int(-i),
                (true, SVal::Float(f)) => SVal::Float(-f),
                (_, v) => v,
            });
            if member == "isNumber" {
                SVal::Bool(parsed.is_some())
            } else {
                parsed.ok_or(format!("Text.toNumber: '{}' is not a number", s))?
            }
        }
        ("text", "format") => {
            if args.is_empty() {
                return Err("Text.format needs a template".into());
            }
            let template = string(a(0), &name)?;
            let mut out = String::new();
            let mut next = 1;
            let mut rest = template;
            while let Some(i) = rest.find("{}") {
                out.push_str(&rest[..i]);
                let value = args.get(next).ok_or(format!("Text.format: the template has more {{}} than values ({})", args.len() - 1))?;
                out.push_str(&value.text());
                next += 1;
                rest = &rest[i + 2..];
            }
            out.push_str(rest);
            if next < args.len() {
                return Err(format!("Text.format: {} value(s) but only {} {{}} in the template", args.len() - 1, next - 1));
            }
            SVal::Str(out)
        }

        ("table", "keys") => SVal::List(map(a(0), &name)?.iter().map(|(k, _)| k.clone()).collect()),
        ("table", "values") => SVal::List(map(a(0), &name)?.iter().map(|(_, v)| v.clone()).collect()),
        ("table", "has") => SVal::Bool(map(a(0), &name)?.iter().any(|(k, _)| same(k, a(1)))),
        ("table", "get") => map(a(0), &name)?.iter().find(|(k, _)| same(k, a(1))).map(|(_, v)| v.clone()).unwrap_or_else(|| a(2).clone()),
        ("table", "merge") => {
            let mut out = map(a(0), &name)?.clone();
            for (k, v) in map(a(1), &name)? {
                match out.iter_mut().find(|(e, _)| same(e, k)) {
                    Some(e) => e.1 = v.clone(),
                    None => out.push((k.clone(), v.clone())),
                }
            }
            SVal::Map(out)
        }
        ("table", "copy") => match a(0) {
            SVal::List(_) | SVal::Map(_) => a(0).clone(),
            other => return Err(format!("Table.copy needs an array or dictionary, got {}", other.type_name())),
        },
        ("table", "reverse") => SVal::List(list(a(0), &name)?.iter().rev().cloned().collect()),
        ("table", "sorted") => {
            let mut items = list(a(0), &name)?.clone();
            let mut bad = false;
            items.sort_by(|x, y| match (x, y) {
                (SVal::Float(a), SVal::Float(b)) if a.is_nan() || b.is_nan() => sort_floats(*a, *b),
                (SVal::Float(a), SVal::Int(b)) if a.is_nan() => sort_floats(*a, *b as f64),
                (SVal::Int(a), SVal::Float(b)) if b.is_nan() => sort_floats(*a as f64, *b),
                _ => compare(x, y).unwrap_or_else(|| {
                bad = true;
                std::cmp::Ordering::Equal
            }),
            });
            if bad {
                return Err("Table.sorted needs an array of numbers or of strings".into());
            }
            SVal::List(items)
        }
        ("table", "contains") => SVal::Bool(list(a(0), &name)?.iter().any(|v| same(v, a(1)))),
        ("table", "indexOf") => SVal::Int(list(a(0), &name)?.iter().position(|v| same(v, a(1))).map(|i| i as i64).unwrap_or(-1)),
        ("table", "count") => SVal::Int(list(a(0), &name)?.iter().filter(|v| same(v, a(1))).count() as i64),
        ("table", "slice") => {
            let items = list(a(0), &name)?;
            let n = items.len() as i64;
            let start = int(a(1), &name)?.clamp(0, n) as usize;
            let end = int(a(2), &name)?.clamp(0, n) as usize;
            SVal::List(if start < end { items[start..end].to_vec() } else { Vec::new() })
        }
        ("table", "concat") => {
            let mut out = list(a(0), &name)?.clone();
            out.extend(list(a(1), &name)?.iter().cloned());
            SVal::List(out)
        }
        ("table", "unique") => {
            let mut out: Vec<SVal> = Vec::new();
            for v in list(a(0), &name)? {
                if !out.iter().any(|o| same(o, v)) {
                    out.push(v.clone());
                }
            }
            SVal::List(out)
        }
        ("table", "range") => {
            let (start, end) = (int(a(0), &name)?, int(a(1), &name)?);
            if end.saturating_sub(start) > 10_000_000 {
                return Err("Table.range: more than 10 million elements".into());
            }
            SVal::List((start..end).map(SVal::Int).collect())
        }
        ("table", "fill") => {
            let n = int(a(0), &name)?;
            if !(0..=10_000_000).contains(&n) {
                return Err(format!("{}: count must be between 0 and 10 million", name));
            }
            SVal::List(vec![a(1).clone(); n as usize])
        }
        ("table", "sum") => {
            let items = list(a(0), &name)?;
            if items.iter().all(|v| matches!(v, SVal::Int(_))) {
                let mut total: i64 = 0;
                for v in items {
                    total = total.wrapping_add(int(v, &name)?);
                }
                SVal::Int(total)
            } else {
                let mut total = 0.0;
                for v in items {
                    total += float(v, &name)?;
                }
                SVal::Float(total)
            }
        }
        ("table", "min") | ("table", "max") => {
            let items = list(a(0), &name)?;
            let mut best = items.first().ok_or(format!("{} of an empty array", name))?.clone();
            for v in &items[1..] {
                let ord = compare(v, &best).ok_or(format!("{} needs numbers or strings", name))?;
                if (member == "min" && ord == std::cmp::Ordering::Less) || (member == "max" && ord == std::cmp::Ordering::Greater) {
                    best = v.clone();
                }
            }
            best
        }
        ("table", "isEmpty") => match a(0) {
            SVal::List(l) => SVal::Bool(l.is_empty()),
            SVal::Map(m) => SVal::Bool(m.is_empty()),
            other => return Err(format!("Table.isEmpty needs an array or dictionary, got {}", other.type_name())),
        },

        ("time", "now") => SVal::Float(epoch().as_secs_f64()),
        ("time", "millis") => SVal::Int(epoch().as_millis() as i64),
        ("time", "clock") => SVal::Float(START.with(|s| (now_millis() - s) / 1000.0)),
        ("time", "sleep") => {
            let ms = int(a(0), &name)?;
            if ms > 0 {
                #[cfg(not(target_arch = "wasm32"))]
                std::thread::sleep(std::time::Duration::from_millis(ms as u64));
                // No threads in the browser: wait on the clock.
                #[cfg(target_arch = "wasm32")]
                {
                    let until = now_millis() + ms as f64;
                    while now_millis() < until {}
                }
            }
            SVal::Null
        }
        ("time", "date") => {
            let (y, mo, d, h, mi, s, wd) = civil(float(a(0), &name)?);
            let parts = [("year", y), ("month", mo), ("day", d), ("hour", h), ("minute", mi), ("second", s), ("weekday", wd)];
            SVal::Map(parts.iter().map(|(k, v)| (SVal::Str(k.to_string()), SVal::Int(*v))).collect())
        }
        ("time", "format") => {
            let (y, mo, d, h, mi, s, _) = civil(float(a(0), &name)?);
            SVal::Str(format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", y, mo, d, h, mi, s))
        }
        ("json", "parse") => {
            let text = string(a(0), &name)?;
            let value = crate::json::parse(text).map_err(|e| format!("Json.parse: {}", e))?;
            from_json(&value)
        }
        ("json", "stringify") => SVal::Str(to_json(a(0), &name)?.to_text()),
        ("json", "pretty") => {
            let mut out = String::new();
            pretty(&to_json(a(0), &name)?, 0, &mut out);
            SVal::Str(out)
        }
        ("fs", "read") => {
            let path = string(a(0), &name)?;
            checked_path(path, "Fs.read")?;
            SVal::Str(read_file(std::path::Path::new(path)).map_err(|e| format!("Fs.read('{}'): {}", path, e))?)
        }
        ("fs", "write") => {
            let path = string(a(0), &name)?;
            checked_path(path, "Fs.write")?;
            write_file(std::path::Path::new(path), string(a(1), &name)?).map_err(|e| format!("Fs.write('{}'): {}", path, e))?;
            SVal::Null
        }
        ("fs", "exists") => {
            let path = string(a(0), &name)?;
            checked_path(path, "Fs.exists")?;
            let path = std::path::Path::new(path);
            SVal::Bool(if virtual_on() { is_file(path) } else { path.exists() })
        }
        // env, path, process, sys, io, url, regex, crypto, random, encoding,
        // semver, net, https: in stdlib_more.rs.
        _ => return more::call(module, member, args, &name),
    })
}

// ==================================================================== numeric types

pub const NUMERIC_TYPES: &[&str] = &["number", "float", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f16", "f32", "f64"];

pub fn is_numeric_type(name: &str) -> bool {
    NUMERIC_TYPES.contains(&name)
}

fn int_range(name: &str) -> Option<(i128, i128)> {
    Some(match name {
        "i8" => (i8::MIN as i128, i8::MAX as i128),
        "i16" => (i16::MIN as i128, i16::MAX as i128),
        "i32" => (i32::MIN as i128, i32::MAX as i128),
        "i64" | "number" => (i64::MIN as i128, i64::MAX as i128),
        "u8" => (0, u8::MAX as i128),
        "u16" => (0, u16::MAX as i128),
        "u32" => (0, u32::MAX as i128),
        // u64 values above i64::MAX cannot be represented by `number` yet.
        "u64" => (0, i64::MAX as i128),
        _ => return None,
    })
}

/// Nearest IEEE 754 half-precision value (ties to even); None on overflow.
pub fn round_f16(x: f64) -> Option<f64> {
    if x.is_nan() || x.is_infinite() || x == 0.0 {
        return Some(x);
    }
    let a = x.abs();
    let mut e = a.log2().floor() as i32;
    if 2f64.powi(e) > a {
        e -= 1;
    }
    if 2f64.powi(e + 1) <= a {
        e += 1;
    }
    let e = e.max(-14); // subnormals share the smallest exponent
    let quantum = 2f64.powi(e - 10);
    let q = a / quantum;
    let floor = q.floor();
    let diff = q - floor;
    let rounded = if diff > 0.5 || (diff == 0.5 && floor % 2.0 != 0.0) { floor + 1.0 } else { floor };
    let r = rounded * quantum;
    if r > 65504.0 {
        return None;
    }
    Some(if x < 0.0 { -r } else { r })
}

/// Converts a number to a sized type.
///
/// `exact` is true for literals and `(Type value)`: a value out of range is
/// an error. Computed values wrap around (two's complement) like the CPU.
pub fn coerce(type_name: &str, value: &SVal, exact: bool) -> Result<SVal, String> {
    if let Some((lo, hi)) = int_range(type_name) {
        let i = match value {
            SVal::Int(i) => *i as i128,
            SVal::Float(f) => {
                return Err(format!(
                    "{} needs a whole number, got {} (convert with Math.floor, Math.round or Math.trunc)",
                    type_name,
                    SVal::Float(*f).text()
                ))
            }
            other => return Err(format!("{} needs a number, got {}", type_name, other.type_name())),
        };
        if i >= lo && i <= hi {
            return Ok(SVal::Int(i as i64));
        }
        if exact {
            return Err(format!("{} does not fit in {} (range {} .. {})", i, type_name, lo, hi));
        }
        let bits = match type_name {
            "i8" | "u8" => 8,
            "i16" | "u16" => 16,
            "i32" | "u32" => 32,
            _ => 64,
        };
        let mask: i128 = (1i128 << bits) - 1;
        let mut wrapped = i & mask;
        if lo < 0 && wrapped > hi {
            wrapped -= 1i128 << bits;
        }
        return Ok(SVal::Int(wrapped as i64));
    }
    let x = match value {
        SVal::Int(i) => *i as f64,
        SVal::Float(f) => *f,
        other => return Err(format!("{} needs a number, got {}", type_name, other.type_name())),
    };
    match type_name {
        "float" | "f64" => Ok(SVal::Float(x)),
        "f32" => {
            let r = x as f32;
            if r.is_infinite() && x.is_finite() {
                if exact {
                    return Err(format!("{} does not fit in f32 (largest is about 3.4e38)", SVal::Float(x).text()));
                }
            }
            Ok(SVal::Float(r as f64))
        }
        "f16" => match round_f16(x) {
            Some(r) => Ok(SVal::Float(r)),
            None if exact => Err(format!("{} does not fit in f16 (largest is 65504)", SVal::Float(x).text())),
            None => Ok(SVal::Float(if x < 0.0 { f64::NEG_INFINITY } else { f64::INFINITY })),
        },
        _ => Ok(value.clone()),
    }
}

/// How a float is shown by both runtimes: whole values keep one decimal
/// (`3.0`), and a value stored in an `f32`/`f16` variable shows its own
/// shortest form (`0.1`, not `0.10000000149011612`): when the value is
/// exactly an f32, its f32 digits are used.
pub fn float_text(f: f64) -> String {
    if f.is_finite() && f.fract() == 0.0 && f.abs() < 1e16 {
        return format!("{:.1}", f);
    }
    // An f16 value: the fewest digits that round back to it.
    if f.is_finite() && round_f16(f) == Some(f) {
        for digits in 1..=5 {
            let text = format!("{:.*e}", digits - 1, f);
            if let Ok(back) = text.parse::<f64>() {
                if round_f16(back) == Some(f) {
                    return format!("{}", back);
                }
            }
        }
    }
    let narrow = f as f32;
    if f.is_finite() && narrow as f64 == f {
        let short = format!("{}", narrow);
        if short.len() < format!("{}", f).len() {
            return short;
        }
    }
    format!("{}", f)
}
