!as StdlibMoreTests

<< Tests for env, path, process, sys, io, url, regex, crypto, random,
<< encoding, semver, net and https. Known answers where they exist
<< (SHA-256 and HMAC test vectors, Base64 of RFC 4648).

link @clpp.env as Env
link @clpp.path as Path
link @clpp.process as Process
link @clpp.sys as Sys
link @clpp.io as Io
link @clpp.url as Url
link @clpp.regex as Regex
link @clpp.crypto as Crypto
link @clpp.random as Random
link @clpp.encoding as Encoding
link @clpp.semver as Semver
link @clpp.net as Net
link @clpp.https as Https
link @clpp.fs as Fs
link @clpp.text as Text

void Expect(bool condition, string what) {
    if (not condition) {
        report("failed: " .: what)
    }
}

void ExpectEqual(string actual, string expected, string what) {
    if (actual != expected) {
        report(`failed: ${what}: got "${actual}", expected "${expected}"`)
    }
}

bool Fails(auto action) {
    try {
        action()
    } catch (e) {
        return true
    }
    return false
}

<< ---------------------------------------------------------------- env
Env.set("CLPP_TEST_VALUE", "abc")
ExpectEqual(Env.get("CLPP_TEST_VALUE"), "abc", "Env.set/get")
Expect(Env.has("CLPP_TEST_VALUE"), "Env.has")
Expect(not Env.has("CLPP_SURELY_MISSING_42"), "Env.has missing")
ExpectEqual(Env.get("CLPP_SURELY_MISSING_42"), "", "Env.get missing")
Expect(find(Env.all(), "CLPP_TEST_VALUE"), "Env.all")
Expect(Fails(func () -> void { Env.set("A=B", "x") }), "Env.set rejects '='")

<< ---------------------------------------------------------------- path
ExpectEqual(Path.separator, "/", "Path.separator")
ExpectEqual(Path.join("a/b", "c.txt"), "a/b/c.txt", "Path.join")
ExpectEqual(Path.join("a/", "/c"), "/c", "Path.join absolute second part")
ExpectEqual(Path.join("", "c"), "c", "Path.join empty")
ExpectEqual(Path.dir("a/b/c.txt"), "a/b", "Path.dir")
ExpectEqual(Path.dir("c.txt"), "", "Path.dir no folder")
ExpectEqual(Path.dir("/c.txt"), "/", "Path.dir root")
ExpectEqual(Path.name("a\\b\\c.txt"), "c.txt", "Path.name backslashes")
ExpectEqual(Path.stem("a/archive.tar.gz"), "archive.tar", "Path.stem")
ExpectEqual(Path.stem("a/.hidden"), ".hidden", "Path.stem dotfile")
ExpectEqual(Path.extension("a/b.JSON"), "JSON", "Path.extension")
ExpectEqual(Path.extension("a/README"), "", "Path.extension none")
ExpectEqual(Path.normalize("a/./b/../c//d"), "a/c/d", "Path.normalize")
ExpectEqual(Path.normalize("../x/.."), "..", "Path.normalize leading ..")
ExpectEqual(Path.normalize("/a/../.."), "/", "Path.normalize above root")
Expect(Path.isAbsolute("/x") and Path.isAbsolute("C:/x") and Path.isAbsolute("C:\\x"), "Path.isAbsolute")
Expect(not Path.isAbsolute("x/y"), "Path.isAbsolute relative")

<< ---------------------------------------------------------------- process / sys
Expect(Process.pid() > 0, "Process.pid")
Expect(Path.isAbsolute(Process.cwd()), "Process.cwd")
Expect(Sys.cpuCount() >= 1, "Sys.cpuCount")
Expect(len(Sys.os()) > 0 and len(Sys.arch()) > 0, "Sys.os/arch")
Expect(Sys.newline == "\n" or Sys.newline == "\r\n", "Sys.newline")
Expect(len(Sys.tempDir()) > 0, "Sys.tempDir")
string program = "git"
Expect(Text.startsWith(Process.run(program, array<string>("--version")), "git version"), "Process.run")
Expect(Process.status(program, array<string>("--version")) == 0, "Process.status ok")
Expect(Process.status(program, array<string>("no-such-command-xyz")) != 0, "Process.status failure")
Expect(Fails(func () -> void { Process.run(program, array<string>("no-such-command-xyz")) }), "Process.run failure is an error")
Expect(Fails(func () -> void { Process.run("clpp-no-such-program", array<string>()) }), "Process.run missing program")

<< ---------------------------------------------------------------- io
Expect(not Io.isTerminal() or Io.isTerminal(), "Io.isTerminal")
Io.write("")

<< ---------------------------------------------------------------- url
ExpectEqual(Url.encode("a b&c=d/é"), "a%20b%26c%3Dd%2F%C3%A9", "Url.encode")
ExpectEqual(Url.decode("a%20b%26c+d%C3%A9"), "a b&c dé", "Url.decode")
ExpectEqual(Url.decode(Url.encode("ção ~-_.")), "ção ~-_.", "Url round trip")
dictionary<string, string> parts = Url.parse("https://ada:pw@example.com:8080/a/b?x=1&y=2#top")
ExpectEqual(parts["scheme"], "https", "Url.parse scheme")
ExpectEqual(parts["user"], "ada:pw", "Url.parse user")
ExpectEqual(parts["host"], "example.com", "Url.parse host")
ExpectEqual(parts["port"], "8080", "Url.parse port")
ExpectEqual(parts["path"], "/a/b", "Url.parse path")
ExpectEqual(parts["query"], "x=1&y=2", "Url.parse query")
ExpectEqual(parts["fragment"], "top", "Url.parse fragment")
ExpectEqual(Url.parse("http://h")["path"], "", "Url.parse no path")
dictionary<string, string> q = Url.parseQuery("?name=Ada%20L&lang=clpp&empty=")
ExpectEqual(q["name"], "Ada L", "Url.parseQuery")
ExpectEqual(q["empty"], "", "Url.parseQuery empty value")
ExpectEqual(Url.query({ a = "1", b = "x y" }), "a=1&b=x%20y", "Url.query")

<< ---------------------------------------------------------------- regex
Expect(Regex.test("^\\d{3}-\\d{4}$", "555-1234"), "Regex.test")
Expect(not Regex.test("^\\d{3}$", "1234"), "Regex.test anchors")
ExpectEqual(Regex.find("[A-Z]\\w+", "hello World and Mars"), "World", "Regex.find")
ExpectEqual(Regex.find("z+", "abc"), "", "Regex.find none")
ExpectEqual(Text.join(Regex.findAll("\\d+", "a1 b22 c333"), ","), "1,22,333", "Regex.findAll")
ExpectEqual(Text.join(Regex.groups("(\\w+)@(\\w+)\\.com", "mail ada@example.com now"), ","), "ada@example.com,ada,example", "Regex.groups")
Expect(len(Regex.groups("x(y)", "abc")) == 0, "Regex.groups none")
ExpectEqual(Regex.replace("(\\w+) (\\w+)", "hello world", "$2 $1"), "world hello", "Regex.replace groups")
ExpectEqual(Regex.replace("a", "banana", "o"), "bonono", "Regex.replace all")
ExpectEqual(Text.join(Regex.split("\\s*,\\s*", "a , b,c ,d"), "|"), "a|b|c|d", "Regex.split")
ExpectEqual(Regex.escape("1+1=2?"), "1\\+1=2\\?", "Regex.escape")
Expect(Regex.test(Regex.escape("a.b*c"), "xa.b*cx"), "Regex.escape matches literally")
ExpectEqual(Regex.find("colou?r", "my color"), "color", "Regex ?")
ExpectEqual(Regex.find("<.+?>", "<a><b>"), "<a>", "Regex lazy")
ExpectEqual(Regex.find("<.+>", "<a><b>"), "<a><b>", "Regex greedy")
ExpectEqual(Regex.find("cat|dog", "hotdog"), "dog", "Regex alternation")
ExpectEqual(Regex.find("[^aeiou ]+", "aei xyz"), "xyz", "Regex negated class")
ExpectEqual(Regex.find("\\bis\\b", "this is"), "is", "Regex word boundary")
ExpectEqual(Regex.find("(?:ab)+", "xababy"), "abab", "Regex non-capturing group")
ExpectEqual(Regex.find("a{2,3}", "aaaa"), "aaa", "Regex {m,n}")
ExpectEqual(Regex.find("é+", "caféé!"), "éé", "Regex unicode")
Expect(Fails(func () -> void { Regex.test("(abc", "abc") }), "Regex unclosed group")
Expect(Fails(func () -> void { Regex.test("*a", "a") }), "Regex nothing to repeat")

<< ---------------------------------------------------------------- crypto
ExpectEqual(Crypto.sha256(""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", "SHA-256 empty")
ExpectEqual(Crypto.sha256("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", "SHA-256 abc")
ExpectEqual(Crypto.sha256("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1", "SHA-256 two blocks")
ExpectEqual(Crypto.hmacSha256("key", "The quick brown fox jumps over the lazy dog"), "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8", "HMAC-SHA-256")
Expect(Crypto.hash("a") == Crypto.hash("a") and Crypto.hash("a") != Crypto.hash("b"), "Crypto.hash")
string id = Crypto.uuid()
Expect(len(id) == 36 and id[14] == "4" and Regex.test("^[0-9a-f-]+$", id), "Crypto.uuid")
Expect(Crypto.uuid() != Crypto.uuid(), "Crypto.uuid unique")
Expect(len(Crypto.randomHex(16)) == 32, "Crypto.randomHex")
Expect(Crypto.randomHex(16) != Crypto.randomHex(16), "Crypto.randomHex random")

<< ---------------------------------------------------------------- random
Random.seed(99)
number first = Random.int(1, 1000000)
float firstFloat = Random.float()
Random.seed(99)
Expect(Random.int(1, 1000000) == first and Random.float() == firstFloat, "Random.seed repeats")
bool inRange = true
for (number i in 0 .. 500) {
    number roll = Random.int(-3, 3)
    float f = Random.float()
    if (roll < -3 or roll > 3 or f < 0.0 or f >= 1.0) {
        inRange = false
    }
}
Expect(inRange, "Random ranges")
Expect(Random.int(5, 5) == 5, "Random.int single value")
Expect(Fails(func () -> void { Random.int(3, 1) }), "Random.int low > high")
Expect(not Random.chance(0.0) and Random.chance(1.0), "Random.chance limits")
array<string> pool = { "a", "b", "c" }
Expect(find(pool, Random.choice(pool)) >= 0, "Random.choice")
Expect(Fails(func () -> void { Random.choice(array<string>()) }), "Random.choice empty")
array<number> ordered = { 1, 2, 3, 4, 5, 6, 7, 8 }
array<number> mixed = Random.shuffle(ordered)
Expect(len(mixed) == 8 and ordered[0] == 1, "Random.shuffle copies")
sort(mixed)
Expect(mixed[0] == 1 and mixed[7] == 8, "Random.shuffle keeps the items")

<< ---------------------------------------------------------------- encoding
ExpectEqual(Encoding.base64("foobar"), "Zm9vYmFy", "Base64 RFC 4648")
ExpectEqual(Encoding.base64("fo"), "Zm8=", "Base64 padding")
ExpectEqual(Encoding.fromBase64("Zm9vYg=="), "foob", "fromBase64")
ExpectEqual(Encoding.fromBase64(Encoding.base64("ção ✓")), "ção ✓", "Base64 round trip")
Expect(Fails(func () -> void { Encoding.fromBase64("%%%") }), "fromBase64 invalid")
ExpectEqual(Encoding.hex("Hi"), "4869", "Encoding.hex")
ExpectEqual(Encoding.fromHex("4869"), "Hi", "Encoding.fromHex")
Expect(Fails(func () -> void { Encoding.fromHex("abc") }), "fromHex odd length")
array<array<string>> rows = Encoding.csv("name,quote\nAda,\"says \"\"hi\"\", ok\"\nBob,\"two\nlines\"\n")
Expect(len(rows) == 3, "Encoding.csv rows")
ExpectEqual(rows[1][1], "says \"hi\", ok", "Encoding.csv quotes")
ExpectEqual(rows[2][1], "two\nlines", "Encoding.csv newline in field")
string csvText = Encoding.toCsv(rows)
ExpectEqual(Encoding.csv(csvText)[1][1], "says \"hi\", ok", "Encoding.toCsv round trip")
auto config = Encoding.toml("title = \"Game\" # comment\n[player]\nspeed = 16\nratio = 0.5\nalive = true\ntags = [\"a\", \"b\"]\n[player.stats]\nhp = 100\n")
ExpectEqual(config["title"], "Game", "TOML string")
Expect(config["player"]["speed"] == 16 and config["player"]["alive"], "TOML table")
Expect(config["player"]["tags"][1] == "b", "TOML array")
Expect(config["player"]["stats"]["hp"] == 100, "TOML nested table")
Expect(Fails(func () -> void { Encoding.toml("name = Ada") }), "TOML unquoted text")
auto yaml = Encoding.yaml("name: Ada\nlevel: 3\nalive: yes\nitems:\n  - sword\n  - shield\nstats:\n  hp: 100\n  mp: 20 # magic\nfriends:\n  - name: Bob\n    level: 2\n")
ExpectEqual(yaml["name"], "Ada", "YAML scalar")
Expect(yaml["level"] == 3 and yaml["alive"], "YAML number and bool")
Expect(yaml["items"][1] == "shield", "YAML list")
Expect(yaml["stats"]["mp"] == 20, "YAML nested mapping")
Expect(yaml["friends"][0]["name"] == "Bob" and yaml["friends"][0]["level"] == 2, "YAML list of mappings")
ExpectEqual(Encoding.escapeXml("<a href=\"x\">Tom & 'Jerry'</a>"), "&lt;a href=&quot;x&quot;&gt;Tom &amp; &apos;Jerry&apos;&lt;/a&gt;", "escapeXml")
ExpectEqual(Encoding.unescapeXml("&lt;b&gt; &#65;&#x42; &amp; &unknown;"), "<b> AB & &unknown;", "unescapeXml")

<< ---------------------------------------------------------------- semver
Expect(Semver.valid("1.2.3") and Semver.valid("1.0.0-beta.2+build.5"), "Semver.valid")
Expect(not Semver.valid("1.2") and not Semver.valid("01.2.3"), "Semver.valid rejects")
dictionary<string, string> v = Semver.parse("v2.10.3-rc.1+sha")
Expect(v["major"] == "2" and v["minor"] == "10" and v["patch"] == "3" and v["pre"] == "rc.1" and v["build"] == "sha", "Semver.parse")
Expect(Semver.compare("1.10.0", "1.9.9") == 1, "Semver.compare numbers")
Expect(Semver.compare("1.0.0-alpha", "1.0.0") == -1, "Semver.compare prerelease")
Expect(Semver.compare("1.0.0-alpha.2", "1.0.0-alpha.10") == -1, "Semver.compare numeric prerelease")
Expect(Semver.compare("1.0.0+a", "1.0.0+b") == 0, "Semver.compare ignores build")
Expect(Semver.satisfies("1.4.2", "^1.2.3") and not Semver.satisfies("2.0.0", "^1.2.3"), "Semver caret")
Expect(Semver.satisfies("0.2.5", "^0.2.1") and not Semver.satisfies("0.3.0", "^0.2.1"), "Semver caret 0.x")
Expect(Semver.satisfies("1.2.9", "~1.2.3") and not Semver.satisfies("1.3.0", "~1.2.3"), "Semver tilde")
Expect(Semver.satisfies("1.5.0", ">=1.2.0 <2.0.0") and not Semver.satisfies("2.0.0", ">=1.2.0 <2.0.0"), "Semver and")
Expect(Semver.satisfies("3.1.0", "^1.0.0 || ^3.0.0"), "Semver or")
Expect(Semver.satisfies("1.9.0", "1.x") and not Semver.satisfies("2.0.0", "1.x"), "Semver x")
ExpectEqual(Semver.bump("1.2.3", "minor"), "1.3.0", "Semver.bump minor")
ExpectEqual(Semver.bump("1.2.3", "major"), "2.0.0", "Semver.bump major")
ExpectEqual(Semver.bump("1.2.3-rc.1", "patch"), "1.2.3", "Semver.bump releases a prerelease")
Expect(Fails(func () -> void { Semver.bump("1.2.3", "huge") }), "Semver.bump bad part")

<< ---------------------------------------------------------------- net
number listener = Net.listen("127.0.0.1", 0)
number port = Net.localPort(listener)
Expect(port > 0, "Net.localPort")
number client = Net.connect("127.0.0.1", port)
number server = Net.accept(listener)
Net.timeout(server, 5000)
Net.send(client, "ping")
ExpectEqual(Net.receive(server, 100), "ping", "Net TCP")
Net.send(server, "pong")
ExpectEqual(Net.receive(client, 100), "pong", "Net TCP reply")
Net.close(client)
ExpectEqual(Net.receive(server, 100), "", "Net closed connection")
Net.close(server)
Net.close(listener)
Expect(Fails(func () -> void { Net.close(listener) }), "Net.close twice")
number a = Net.udpOpen("127.0.0.1", 0)
number b = Net.udpOpen("127.0.0.1", 0)
Net.timeout(b, 5000)
Net.udpSend(a, "127.0.0.1", Net.localPort(b), "hello udp")
ExpectEqual(Net.udpReceive(b, 100), "hello udp", "Net UDP")
Net.close(a)
Net.close(b)
Expect(Fails(func () -> void { Net.connect("127.0.0.1", 1) }), "Net.connect refused")

<< ---------------------------------------------------------------- https (offline: file:// and a closed port)
string pagePath = Path.join(Sys.tempDir(), "clpp_https_test_page.txt")
string copyPath = Path.join(Sys.tempDir(), "clpp_https_test_copy.txt")
Fs.write(pagePath, "hello from a file")
string page = "file:///" .: Text.trimStart(pagePath)
if (Text.startsWith(pagePath, "/")) {
    page = "file://" .: pagePath
}
ExpectEqual(Https.get(page), "hello from a file", "Https.get")
Https.download(page, copyPath)
ExpectEqual(Fs.read(copyPath), "hello from a file", "Https.download")
Expect(Https.status("http://127.0.0.1:1/") == 0, "Https.status without an answer")
Expect(Fails(func () -> void { Https.get("http://127.0.0.1:1/") }), "Https.get failure")

post("stdlib more tests passed")
