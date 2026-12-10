"""Builds the CL++ tutorial site (docs/learn/*.html) from lessons.py.

    python docs/learn/build.py           build the site (English and pt/)
    python docs/learn/build.py --check   build into a temporary folder (CI)
    python docs/learn/build.py --todo    write i18n/pt.todo.txt: texts not translated yet

The Portuguese pages use the catalog i18n/pt.txt: one line per text,
`@<key> <translation>`, where the key is the start of the SHA-1 of the English
text. When the English text changes its key changes too, so the old
translation stops being used and the build reports it as missing (the page
shows the English text until then).

Every example is run with clpp-boot and the real output is shown under it, so
the examples cannot go stale: an example that fails stops the build, unless it
is marked as an error example (then its error message is shown instead).
"""

import hashlib
import html
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
sys.path.insert(0, str(HERE))
from lessons import LESSONS  # noqa: E402

I18N = HERE / "i18n"

# Words of the page itself, per language.
UI = {
    "en": {
        "lang": "en", "note": "Note:", "tip": "Tip:", "example": "Example", "error_example": "Example with an error",
        "output": "Output", "error": "Error", "copy": "Copy", "copied": "Copied", "main_file": "main file",
        "previous": "Previous", "next": "Next", "theme": "Theme", "theme_title": "Dark or light",
        "tutorial": "Tutorial", "reference": "Reference", "exercises": "Exercises",
        "hero_title": "Learn CL++", "hero_text": "A small, typed language for games and tools, with a compiler written in CL++ itself.",
        "hero_link": "Start learning CL++ now", "description": "CL++ tutorial",
        "footer": "CL++ tutorial. Every example on this page was run by clpp-boot when the site was built.",
        "other": "PT", "other_title": "Em português",
        "bench_head": ["Benchmark", "What it measures", "Interpreter", "clpp-vm", "Speed-up"],
        "bench_note": "Measured on {machine}, {date}, median of {runs} runs. Both runtimes printed the same output for every benchmark.",
        "bench_missing": "run <code>python benchmarks/run.py</code> to measure this machine.",
        "try": "Try it", "try_title": "Edit and run this example in the playground", "playground": "Playground",
        "play_run": "Run", "play_share": "Share", "play_check": "Type check first", "play_keys": "Ctrl+Enter runs",
        "play": {"loading": "Loading the interpreter...", "running": "Running...", "finished": "Finished in {s} s.",
                 "failed": "Stopped by an error after {s} s.", "exited": "Process.exit({code}) after {s} s.",
                 "stopped": "Stopped.", "timeout": "stopped: the program ran for more than {s} seconds",
                 "cut": "... (output cut)", "crash": "the interpreter crashed:", "stack": "error: the browser ran out of stack (nesting too deep for the playground; clpp-boot goes much deeper)", "copied": "Link copied", "noworker": "This browser cannot run the playground from a file: serve the folder (python -m http.server) and open it there."},
    },
    "pt": {
        "lang": "pt-BR", "note": "Nota:", "tip": "Dica:", "example": "Exemplo", "error_example": "Exemplo com erro",
        "output": "Saída", "error": "Erro", "copy": "Copiar", "copied": "Copiado", "main_file": "arquivo principal",
        "previous": "Anterior", "next": "Próxima", "theme": "Tema", "theme_title": "Escuro ou claro",
        "tutorial": "Tutorial", "reference": "Referência", "exercises": "Exercícios",
        "hero_title": "Aprenda CL++", "hero_text": "Uma linguagem pequena e tipada para jogos e ferramentas, com um compilador escrito na própria CL++.",
        "hero_link": "Comece a aprender CL++ agora", "description": "Tutorial de CL++",
        "footer": "Tutorial de CL++. Todos os exemplos desta página foram executados pelo clpp-boot quando o site foi gerado.",
        "other": "EN", "other_title": "In English",
        "bench_head": ["Benchmark", "O que mede", "Interpretador", "clpp-vm", "Ganho"],
        "bench_note": "Medido em {machine}, {date}, mediana de {runs} execuções. Os dois motores imprimiram a mesma saída em todos os benchmarks.",
        "bench_missing": "rode <code>python benchmarks/run.py</code> para medir esta máquina.",
        "try": "Testar", "try_title": "Editar e rodar este exemplo no playground", "playground": "Playground",
        "play_run": "Rodar", "play_share": "Compartilhar", "play_check": "Checar tipos antes", "play_keys": "Ctrl+Enter roda",
        "play": {"loading": "Carregando o interpretador...", "running": "Rodando...", "finished": "Terminou em {s} s.",
                 "failed": "Parou por um erro depois de {s} s.", "exited": "Process.exit({code}) depois de {s} s.",
                 "stopped": "Parado.", "timeout": "parado: o programa rodou por mais de {s} segundos",
                 "cut": "... (saída cortada)", "crash": "o interpretador falhou:", "stack": "erro: a pilha do navegador acabou (aninhamento fundo demais para o playground; o clpp-boot vai bem mais fundo)", "copied": "Link copiado", "noworker": "Este navegador não roda o playground a partir de um arquivo: sirva a pasta (python -m http.server) e abra por lá."},
    },
}


def text_key(text: str) -> str:
    return hashlib.sha1(text.encode("utf-8")).hexdigest()[:10]


def load_catalog(lang: str) -> dict:
    """`@key translation` lines; other lines (comments, blank) are ignored."""
    path = I18N / f"{lang}.txt"
    catalog = {}
    if path.exists():
        for line in path.read_text(encoding="utf-8").splitlines():
            if line.startswith("@") and " " in line:
                key, text = line[1:].split(" ", 1)
                catalog[key] = text
    return catalog


class Lang:
    """The language being built: translates texts, remembers what is missing."""

    def __init__(self, code: str):
        self.code = code
        self.ui = UI[code]
        self.catalog = load_catalog(code) if code != "en" else {}
        self.missing = {}

    def t(self, text: str) -> str:
        if self.code == "en":
            return text
        key = text_key(text)
        if key in self.catalog:
            return self.catalog[key]
        if not translatable(text):
            return text
        # Texts made from data (benchmark numbers) and API entries written as
        # "`signature`: Description." are translated by their parts.
        for pattern, replace in PATTERNS.get(self.code, []):
            m = re.fullmatch(pattern, text)
            if m:
                return replace(m, self.t)
        self.missing[key] = text
        return text


PATTERNS = {
    "pt": [
        (r"(\d+(?:\.\d+)?)x faster", lambda m, t: f"{m.group(1)}x mais rápido"),
        (
            r"Times on (.+), best of (\d+) runs \((.+)\), produced by `python benchmarks/run.py`, which also checks both outputs are equal:",
            lambda m, t: f"Tempos em {m.group(1)}, melhor de {m.group(2)} execuções ({m.group(3)}), gerados por "
            "`python benchmarks/run.py`, que também confere se as duas saídas são iguais:",
        ),
        (r"(`[^`]+`): (.+)", lambda m, t: f"{m.group(1)}: {t(m.group(2))}"),
    ],
}


def translatable(text: str) -> bool:
    """Only texts with words outside `code` need a translation; a bare name
    such as `Math.pi` or `assertEqual` stays as it is."""
    if re.fullmatch(r"@?\w+(?:(?:\.|::)\w+)+", text) or re.fullmatch(r"[a-z]+[A-Z]\w*", text):
        return False
    if text in CONTROL | DECLARATIONS | TYPES | BUILTINS | CONSTANTS | {"assert", "assertEqual", "freeze", "unfreeze", "isfreeze"}:
        return False
    return bool(re.search(r"[A-Za-z]{2,}", re.sub(r"`[^`]*`", "", text)))


LANG = Lang("en")

EXE = ROOT / "bootstrap" / "target" / "release" / ("clpp-boot.exe" if sys.platform == "win32" else "clpp-boot")

CONTROL = {
    "if", "else", "while", "do", "for", "in", "guard", "try", "catch", "break", "continue", "return",
    "match", "and", "or", "not", "shl", "shr",
}
DECLARATIONS = {"def", "enum", "class", "link", "as", "export", "extern", "comptime", "const", "func", "template", "typename", "public", "private"}
TYPES = {
    "auto", "number", "float", "string", "bool", "void", "array", "dictionary", "optional",
    "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f16", "f32", "f64",
}
BUILTINS = {"post", "warn", "report", "len", "push", "pop", "insert", "remove", "find", "sort", "args"}
CONSTANTS = {"true", "false", "null"}

TOKEN = re.compile(
    r"(?P<comment><<\{.*?\}>>|<<\[.*?\]>>|<<[^\n]*)"
    r"|(?P<string>\"(?:[^\"\\\n]|\\.)*\"|'(?:[^'\\\n]|\\.)*'|`(?:[^`\\]|\\.)*`)"
    r"|(?P<number>\b0[xX][0-9A-Fa-f_]+\b|\b0[bB][01_]+\b|\b\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?\b)"
    r"|(?P<this>@this\b)"
    r"|(?P<member>@[A-Za-z_]\w*)"
    r"|(?P<word>[A-Za-z_]\w*)"
    r"|(?P<directive>!as\b|!style\b)"
    r"|(?P<op>\.:|::|\.\.|->|=>)"
    r"|(?P<operator>[-+*/%=<>!&|^~?:]+)"
    r"|(?P<punct>[,;.])",
    re.S,
)


def span(kind, text):
    return f'<span class="{kind}">{html.escape(text)}</span>' if kind else html.escape(text)


def word_kind(code, m):
    text = m.group(0)
    before = code[:m.start()].rstrip(" ")
    after = code[m.end():]
    calls = after.lstrip(" ").startswith("(")
    if before.endswith("::"):
        return "enum"
    if before.endswith(".") and not before.endswith(".."):
        return "call" if calls else "prop"
    if text in CONTROL:
        return "kw"
    if text in DECLARATIONS:
        return "decl"
    if text in TYPES:
        return "ty"
    if text in CONSTANTS:
        return "const"
    if text in BUILTINS and calls:
        return "fn"
    if calls:
        return "call"
    if re.fullmatch(r"[A-Z][A-Z0-9_]+", text):
        return "const"
    if text[:1].isupper():
        return "ns" if re.match(r"\.[A-Za-z_]", after) else "name"
    return "var"


def highlight(code: str) -> str:
    out = []
    last = 0
    for m in TOKEN.finditer(code):
        out.append(html.escape(code[last:m.start()]))
        text = m.group(0)
        kind = m.lastgroup
        if kind == "word":
            out.append(span(word_kind(code, m), text))
        elif kind == "member":
            calls = code[m.end():].lstrip(" ").startswith("(")
            out.append(span("this", "@") + span("call" if calls else "prop", text[1:]))
        elif kind == "string" and text.startswith("`"):
            # Template: color ${ } and keep the inside readable.
            parts = re.split(r"(\$\{[^}]*\})", text)
            for part in parts:
                if part.startswith("${"):
                    out.append(span("tpl", "${") + highlight(part[2:-1]) + span("tpl", "}"))
                else:
                    out.append(span("str", part))
        else:
            out.append(span({"comment": "comment", "string": "str", "number": "num", "this": "this", "directive": "decl", "op": "op", "operator": "oper", "punct": "punct"}[kind], text))
        last = m.end()
    out.append(html.escape(code[last:]))
    return "".join(out)


_RUNS = {}


def run_example(code: str, lesson: str, expect_error: bool, files: dict) -> str:
    """Runs an example with clpp-boot and returns what it prints (once per
    example: both languages show the same program)."""
    key = (code, lesson, expect_error, tuple(sorted(files.items())))
    if key not in _RUNS:
        _RUNS[key] = _run_example(code, lesson, expect_error, files)
    return _RUNS[key]


def shown_code(code: str) -> str:
    """The code as shown: `<<` comments translated (the program is the same)."""
    out, last = [], 0
    for m in TOKEN.finditer(code):
        text = m.group(0)
        # Line comments only: `<<` inside a string is text the program prints.
        if m.lastgroup == "comment" and not text.startswith(("<<{", "<<[")):
            body = text[2:]
            lead = body[: len(body) - len(body.lstrip())]
            out.append(code[last:m.start()] + "<<" + lead + LANG.t(body.strip()))
            last = m.end()
    out.append(code[last:])
    return "".join(out)


def _run_example(code: str, lesson: str, expect_error: bool, files: dict) -> str:
    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = pathlib.Path(tmp)
        for name, text in files.items():
            (tmp_path / name).write_text(text, encoding="utf-8")
        source = tmp_path / "example.clp"
        source.write_text(code, encoding="utf-8")
        env = {**dict(__import__("os").environ), "NO_COLOR": "1"}
        if expect_error:
            # Static errors (types, missing cases) come from the checker.
            checked = subprocess.run([str(EXE), "check", "example.clp"], cwd=tmp, capture_output=True, text=True, encoding="utf-8", env=env)
            if checked.returncode != 0:
                lines = [l.strip().lstrip("= ") for l in checked.stdout.splitlines() if l.startswith("error:") or "help:" in l]
                return "\n".join(lines)
        result = subprocess.run([str(EXE), "example.clp"], cwd=tmp, capture_output=True, text=True, encoding="utf-8", env=env, stdin=subprocess.DEVNULL)
        stdout = result.stdout.replace("\r\n", "\n")
        stderr = result.stderr.replace("\r\n", "\n")
        if expect_error:
            if result.returncode == 0:
                sys.exit(f"[{lesson}] example was expected to fail but succeeded:\n{code}")
            # Keep the first line of the report and its help line.
            lines = [l for l in stderr.splitlines() if l.startswith("error:") or "help:" in l]
            return stdout + "\n".join(l.strip().lstrip("= ") for l in lines)
        if result.returncode != 0:
            sys.exit(f"[{lesson}] example failed:\n{code}\n--- error ---\n{stderr}")
        # A good example must also be clean for the type checker and the editor.
        checked = subprocess.run([str(EXE), "check", "example.clp"], cwd=tmp, capture_output=True, text=True, encoding="utf-8", env=env)
        if checked.returncode != 0:
            sys.exit(f"[{lesson}] example runs but has type errors:\n{code}\n--- check ---\n{checked.stdout}")
        return stdout.rstrip("\n")


def slug(title: str) -> str:
    return re.sub(r"[^a-z0-9]+", "_", title.lower()).strip("_")


def inline(text: str) -> str:
    """`code` and **bold** in paragraphs."""
    text = html.escape(text)
    text = re.sub(r"`([^`]+)`", r"<code>\1</code>", text)
    text = re.sub(r"\*\*([^*]+)\*\*", r"<strong>\1</strong>", text)
    text = re.sub(r"\[([^\]]+)\]\((https://[^)\s]+)\)", r'<a href="\2">\1</a>', text)
    text = re.sub(r"(?<![*\w])\*([^*\s][^*]*?)\*(?![*\w])", r"<em>\1</em>", text)
    return text


def render_block(block, lesson_title):
    kind = block[0]
    t, ui = LANG.t, LANG.ui
    if kind == "p":
        return f"<p>{inline(t(block[1]))}</p>"
    if kind == "h2":
        return f"<h2>{inline(t(block[1]))}</h2>"
    if kind == "note":
        return f'<div class="note"><strong>{ui["note"]}</strong> {inline(t(block[1]))}</div>'
    if kind == "tip":
        return f'<div class="tip"><strong>{ui["tip"]}</strong> {inline(t(block[1]))}</div>'
    if kind == "list":
        return "<ul>" + "".join(f"<li>{inline(t(item))}</li>" for item in block[1]) + "</ul>"
    if kind == "table":
        header, *rows = block[1]
        head = "".join(f"<th>{inline(t(h))}</th>" for h in header)
        body = "".join("<tr>" + "".join(f"<td>{inline(t(c))}</td>" for c in row) + "</tr>" for row in rows)
        return f'<table class="ref"><tr>{head}</tr>{body}</table>'
    if kind == "bench":
        import json
        data_path = ROOT / "benchmarks" / "results.json"
        if not data_path.exists():
            return f'<div class="note"><strong>{ui["note"]}</strong> {ui["bench_missing"]}</div>'
        data = json.loads(data_path.read_text(encoding="utf-8"))
        rows = "".join(
            f"<tr><td><code>{html.escape(r['name'])}.clp</code></td><td>{inline(t(r['what']))}</td>"
            f"<td>{r['interpreter']:.3f} s</td><td>{r['vm']:.3f} s</td><td><strong>{r['speedup']}×</strong></td></tr>"
            for r in data["results"]
        )
        head = "".join(f"<th>{h}</th>" for h in ui["bench_head"])
        note = ui["bench_note"].format(machine=html.escape(data["machine"]), date=data["date"], runs=data["runs"])
        return f'<table class="ref"><tr>{head}</tr>{rows}</table><p>{note}</p>'
    if kind == "playground":
        import json
        up = "../" if LANG.code != "en" else ""
        start = 'post("Hello from the browser!")\n\nfor (number i in 1 .. 3) {\n    post("line " .: i)\n}\n'
        return (
            f'<div class="play"><div class="play-bar"><button id="play-run">&#9654; {ui["play_run"]}</button>'
            f'<button id="play-share">{ui["play_share"]}</button>'
            f'<label><input type="checkbox" id="play-check" checked> {ui["play_check"]}</label>'
            f'<span class="play-keys">{ui["play_keys"]}</span></div>'
            f'<textarea id="play-src" spellcheck="false" autocapitalize="off" autocomplete="off">{html.escape(start)}</textarea>'
            f'<div class="output"><span>{ui["output"]} <em id="play-status"></em></span><pre id="play-out"></pre></div></div>'
            f'<script src="{up}clpp-wasm.js"></script>'
            f'<script src="{up}playground.js" data-ui="{html.escape(json.dumps(ui["play"]))}"></script>'
        )
    if kind == "syntax":
        return f'<div class="syntax"><pre><code>{highlight(shown_code(block[1].strip()))}</code></pre></div>'
    if kind in ("example", "error"):
        code = block[1].strip("\n")
        files = block[2] if len(block) > 2 else {}
        output = run_example(code, lesson_title, kind == "error", files)
        label = ui["example"] if kind == "example" else ui["error_example"]
        out_label = ui["output"] if kind == "example" else ui["error"]
        copy = f'<button class="copy" title="{ui["copy"]}">{ui["copy"]}</button>'
        # One-file examples open in the playground, ready to edit and run.
        try_it = "" if files else f'<button class="try" title="{ui["try_title"]}">&#9654; {ui["try"]}</button>'
        # The other files the example links, shown above it with their names.
        others = "".join(
            f'<div class="file"><span>{html.escape(name)}</span>{copy}'
            f'<pre><code>{highlight(shown_code(text.strip(chr(10))))}</code></pre></div>'
            for name, text in files.items()
        )
        main_name = f'<span class="main-name">{ui["main_file"]}</span>' if files else ""
        return (
            f'<div class="example"><h3>{label}</h3>{others}'
            f'<div class="code">{main_name}{try_it}{copy}<pre><code>{highlight(shown_code(code))}</code></pre></div>'
            f'<div class="output {"bad" if kind == "error" else ""}"><span>{out_label}</span><pre>{html.escape(output) or "&nbsp;"}</pre></div></div>'
        )
    raise ValueError(f"unknown block {kind}")


CSS = """
:root{--bg:#0D1117;--top:#010409;--top2:#161B22;--side:#0F141B;--side-hover:#1A2230;--accent:#1F6FEB;--accent2:#1858C4;--hi:#58A6FF;
--link:#58A6FF;--text:#C9D1D9;--strong:#F0F6FC;--muted:#8B949E;--panel:#161B22;--code:#0A0E14;--border:#2A3340;
--note:#132238;--note-b:#58A6FF;--tip:#0E2629;--tip-b:#39C5CF;--bad:#F85149;--bad-text:#FF9B93;
--kw:#569CD6;--decl:#4FC1FF;--ty:#4EC9B0;--var:#9CDCFE;--oper:#D4D4D4;--punct:#8B949E;--bracket:#C586C0;--name:#DCDCAA;--ns:#4EC9B0;--call:#DCDCAA;--fn:#DCDCAA;--prop:#9CDCFE;
--this:#569CD6;--str:#CE9178;--num:#B5CEA8;--const:#4FC1FF;--com:#6A9955;--op:#D4D4D4}
:root[data-theme=light]{--bg:#FFFFFF;--top:#0D1B2E;--top2:#1B2E4A;--side:#F3F6FA;--side-hover:#E3EBF5;--accent:#0969DA;--accent2:#0550AE;--hi:#0969DA;
--link:#0969DA;--text:#24292F;--strong:#0B1220;--muted:#57606A;--panel:#F3F6FA;--code:#FFFFFF;--border:#D0D7DE;
--note:#E7F1FD;--note-b:#0969DA;--tip:#E3F6F7;--tip-b:#1B8C95;--bad:#CF222E;--bad-text:#A40E26;
--kw:#0000FF;--decl:#0550AE;--ty:#267F99;--var:#001080;--oper:#383A42;--punct:#57606A;--bracket:#8E2FB0;--name:#795E26;--ns:#267F99;--call:#795E26;--fn:#795E26;--prop:#001080;
--this:#0000FF;--str:#A31515;--num:#098658;--const:#0550AE;--com:#008000;--op:#383A42}
*{box-sizing:border-box}html,body{margin:0;background:var(--bg);color:var(--text);font:16px/1.65 "Segoe UI",Verdana,system-ui,sans-serif}
a{color:var(--link)}strong{color:var(--strong)}
header{position:sticky;top:0;z-index:10;display:flex;align-items:center;gap:18px;height:54px;padding:0 16px;background:var(--top);color:#fff;border-bottom:3px solid var(--accent)}
header .logo{display:flex;align-items:center;gap:8px;font-weight:800;font-size:22px;color:#fff;text-decoration:none;letter-spacing:.5px}
header .logo img{width:28px;height:28px;border-radius:6px}
header .logo span{color:var(--hi)}
header nav a{color:#D4D4D4;text-decoration:none;padding:16px 12px;font-size:15px}
header nav a:hover,header nav a.on{background:var(--top2);color:#fff}
header nav a.on{box-shadow:inset 0 -3px 0 var(--hi)}
header .grow{flex:1}
#menu{display:none;background:none;border:0;color:#fff;font-size:24px;cursor:pointer}
#lang{color:#fff;text-decoration:none;border:1px solid #4A4D57;border-radius:5px;padding:4px 10px;font-size:14px;font-weight:600}
#lang:hover{background:var(--top2)}
#theme{background:var(--top2);color:#fff;border:1px solid #4A4D57;border-radius:5px;padding:5px 11px;cursor:pointer}
.layout{display:flex;min-height:calc(100vh - 54px)}
aside{width:235px;flex:none;background:var(--side);padding:10px 0 40px;position:sticky;top:54px;height:calc(100vh - 54px);overflow-y:auto;border-right:1px solid var(--border)}
aside h4{margin:16px 16px 4px;font-size:13px;letter-spacing:.06em;text-transform:uppercase;color:var(--hi)}
aside a{display:block;padding:4px 16px 4px 22px;color:var(--text);text-decoration:none;font-size:15px;border-left:3px solid transparent}
aside a:hover{background:var(--side-hover);color:var(--strong)}
aside a.on{background:var(--accent);color:#fff;border-left-color:var(--hi)}
main{flex:1;min-width:0;max-width:920px;padding:18px 34px 60px}
h1{font-size:40px;font-weight:600;margin:6px 0 12px;color:var(--strong)}
h2{font-size:27px;font-weight:600;margin:34px 0 10px;color:var(--strong)}
.pager{display:flex;justify-content:space-between;margin:14px 0 18px}
.pager a{background:var(--accent);color:#fff;text-decoration:none;padding:8px 18px;border-radius:6px;font-size:15px;font-weight:600}
.pager a:hover{background:var(--accent2)}.pager span{flex:1}
hr{border:0;border-top:1px solid var(--border);margin:24px 0}
code{font-family:Consolas,"Cascadia Mono",Menlo,monospace;font-size:15px;color:var(--hi);background:var(--panel);padding:1px 5px;border-radius:4px}
pre code{color:var(--text);background:none;padding:0}
.example{background:var(--panel);border:1px solid var(--border);border-radius:8px;padding:10px 18px 18px;margin:20px 0}
.example h3{margin:4px 0 10px;font-size:21px;font-weight:600;color:var(--strong)}
.code{position:relative;background:var(--code);border-left:4px solid var(--accent);border-radius:4px;padding:12px 16px;overflow-x:auto}
.code pre,.syntax pre,.output pre{margin:0;font-family:Consolas,"Cascadia Mono",Menlo,monospace;font-size:15px;line-height:1.55;white-space:pre}
.copy{position:absolute;top:8px;right:8px;background:var(--accent);color:#fff;border:0;border-radius:4px;padding:3px 10px;font-size:13px;cursor:pointer;opacity:.9}
.try{position:absolute;top:8px;right:84px;background:var(--panel);color:var(--hi);border:1px solid var(--accent);border-radius:4px;padding:2px 10px;font-size:13px;cursor:pointer}
.try:hover{background:var(--accent);color:#fff}
.play-bar{display:flex;align-items:center;gap:12px;flex-wrap:wrap;margin-bottom:10px;font-size:14px;color:var(--muted)}
.play-bar button{background:var(--accent);color:#fff;border:0;border-radius:5px;padding:7px 18px;font-size:15px;font-weight:600;cursor:pointer}
.play-bar button:disabled{opacity:.5;cursor:default}.play-bar #play-share{background:var(--panel);color:var(--hi);border:1px solid var(--accent)}
.play-keys{margin-left:auto}
#play-src{box-sizing:border-box;width:100%;min-height:340px;resize:vertical;background:var(--code);color:var(--text);border:1px solid var(--border);border-left:4px solid var(--accent);border-radius:4px;padding:12px 16px;font-family:Consolas,"Cascadia Mono",Menlo,monospace;font-size:15px;line-height:1.55;tab-size:4;white-space:pre;outline:none}
#play-src:focus{border-color:var(--hi)}
#play-out{min-height:1.5em;max-height:420px;overflow:auto;white-space:pre-wrap}.play-err{color:var(--bad-text)}
#play-status{text-transform:none;letter-spacing:0;font-style:normal;margin-left:8px}
.file{position:relative;background:var(--code);border-left:4px solid var(--tip-b);border-radius:4px;padding:8px 16px 12px;margin-bottom:10px;overflow-x:auto}
.file>span,.code>.main-name{display:block;font-size:12px;letter-spacing:.06em;color:var(--tip-b);margin-bottom:4px;font-family:Consolas,"Cascadia Mono",Menlo,monospace}
.code>.main-name{color:var(--hi)}
.file pre{margin:0;font-family:Consolas,"Cascadia Mono",Menlo,monospace;font-size:15px;line-height:1.55;white-space:pre}
.file pre code{color:var(--bracket)}
.output{margin-top:10px;background:var(--code);border-left:4px solid var(--hi);border-radius:4px;padding:8px 16px;overflow-x:auto}
.output pre{color:var(--strong)}
.output>span{display:block;font-size:12px;letter-spacing:.06em;text-transform:uppercase;color:var(--muted);margin-bottom:2px}
.output.bad{border-left-color:var(--bad)}.output.bad pre{color:var(--bad-text)}
.syntax{background:var(--code);border-left:4px solid var(--tip-b);border-radius:4px;padding:12px 16px;margin:14px 0;overflow-x:auto}
.note,.tip{border-left:5px solid var(--note-b);background:var(--note);padding:12px 16px;margin:16px 0;border-radius:4px}
.tip{border-left-color:var(--tip-b);background:var(--tip)}
table.ref{border-collapse:collapse;width:100%;margin:14px 0;font-size:15px}
table.ref th{background:var(--accent);color:#fff;text-align:left}
table.ref th,table.ref td{border:1px solid var(--border);padding:7px 10px;vertical-align:top}
table.ref tr:nth-child(even) td{background:var(--panel)}
.kw{color:var(--kw);font-weight:700}.decl{color:var(--decl);font-weight:700}.ty{color:var(--ty)}.name{color:var(--name)}
.ns{color:var(--ns)}.call{color:var(--call)}.fn{color:var(--fn)}.prop{color:var(--prop)}.this{color:var(--this);font-style:italic}
.str{color:var(--str)}.num{color:var(--num)}.const{color:var(--const);font-weight:700}.enum{color:var(--const);font-style:italic}
.comment{color:var(--com);font-style:italic}.var{color:var(--var)}.oper{color:var(--oper)}.punct{color:var(--punct)}
.code pre code,.syntax pre code{color:var(--bracket)}.op{color:var(--op)}.tpl{color:var(--this);font-weight:700}
.hero{background:linear-gradient(135deg,#0B3D91 0%,#1F6FEB 55%,#58A6FF 100%);color:#fff;border-radius:10px;padding:28px 30px;margin:10px 0 22px;box-shadow:0 6px 24px #0006}
.hero h1{margin:0 0 6px;font-size:48px;color:#fff}.hero p{margin:0 0 16px;font-size:18px}
.hero a{display:inline-block;background:#0D1117;color:#58A6FF;font-weight:700;text-decoration:none;padding:10px 22px;border-radius:6px}
.hero a:hover{background:#000}
footer{color:var(--muted);font-size:13px;margin-top:40px}
@media (max-width:820px){#menu{display:block}aside{position:fixed;left:-260px;top:54px;z-index:9;transition:left .2s;box-shadow:2px 0 10px #0008}
aside.open{left:0}main{padding:14px 16px 50px}h1{font-size:32px}header nav{display:none}.hero h1{font-size:36px}}
"""

JS = """
for(const b of document.querySelectorAll('.copy')){b.onclick=()=>{const t=b.parentElement.querySelector('code').innerText;
const was=b.textContent;navigator.clipboard.writeText(t).then(()=>{b.textContent=b.dataset.done;setTimeout(()=>b.textContent=was,1200)})}}
document.getElementById('menu').onclick=()=>document.querySelector('aside').classList.toggle('open');
const root=document.documentElement,saved=(()=>{try{return localStorage.getItem('clpp-theme')}catch(e){return null}})();
if(saved)root.dataset.theme=saved;
document.getElementById('theme').onclick=()=>{root.dataset.theme=root.dataset.theme==='light'?'dark':'light';
try{localStorage.setItem('clpp-theme',root.dataset.theme)}catch(e){}};
for(const b of document.querySelectorAll('.try')){b.onclick=()=>{const t=b.parentElement.querySelector('code').innerText;
try{sessionStorage.setItem('clpp-try',t)}catch(e){}location.href='playground.html'}}
const on=document.querySelector('aside a.on');if(on)on.scrollIntoView({block:'center'});
"""


def blue_icon(source, target):
    """The logo in the site's blue: the hue of each pixel turned from red to
    blue. Without Pillow, the logo is copied as it is."""
    try:
        from PIL import Image
    except ImportError:
        shutil.copy(source, target)
        return
    import colorsys
    im = Image.open(source).convert("RGBA")
    pixels = im.load()
    for y in range(im.height):
        for x in range(im.width):
            r, g, b, a = pixels[x, y]
            if a == 0:
                continue
            h, l, sat = colorsys.rgb_to_hls(r / 255, g / 255, b / 255)
            if sat > 0.25:
                h = (h + 0.6) % 1.0
            nr, ng, nb = colorsys.hls_to_rgb(h, l, sat)
            pixels[x, y] = (round(nr * 255), round(ng * 255), round(nb * 255), a)
    im.save(target)


def page(lesson, index, lessons, sidebar_html, name):
    """`name`: this page's file name, the same in both languages."""
    ui = LANG.ui
    title = lesson["title"]
    shown_title = LANG.t(title)
    prev_link = f'<a href="{slug(lessons[index - 1]["title"])}.html">&#10094; {ui["previous"]}</a>' if index > 0 else "<span></span>"
    next_link = f'<a href="{slug(lessons[index + 1]["title"])}.html">{ui["next"]} &#10095;</a>' if index + 1 < len(lessons) else "<span></span>"
    pager = f'<div class="pager">{prev_link}<span></span>{next_link}</div>'
    body = "\n".join(render_block(b, title) for b in lesson["blocks"])
    heading = f"<h1>{inline(LANG.t(lesson.get('heading', title)))}</h1>" if not lesson.get("hero") else ""
    hero = ""
    if lesson.get("hero"):
        hero = (
            f'<div class="hero"><h1>{ui["hero_title"]}</h1><p>{ui["hero_text"]}</p>'
            f'<a href="{slug(lessons[1]["title"])}.html">{ui["hero_link"]} &raquo;</a></div>'
        )
    # English pages are at the top, Portuguese ones in pt/: icon and switch.
    up = "../" if LANG.code != "en" else ""
    other = f"pt/{name}" if LANG.code == "en" else f"../{name}"
    return f"""<!doctype html>
<html lang="{ui["lang"]}" data-theme="dark"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>CL++ {html.escape(shown_title)}</title><meta name="description" content="{ui["description"]}: {html.escape(shown_title)}">
<link rel="icon" href="{up}icon.png"><style>{CSS}</style></head>
<body><header><button id="menu" aria-label="Menu">&#9776;</button><a class="logo" href="index.html"><img src="{up}icon.png" alt="">CL<span>++</span></a>
<nav><a class="on" href="index.html">{ui["tutorial"]}</a><a href="reference.html">{ui["reference"]}</a><a href="exercises.html">{ui["exercises"]}</a><a href="playground.html">{ui["playground"]}</a></nav>
<span class="grow"></span><a id="lang" href="{other}" title="{ui["other_title"]}" hreflang="{"pt-BR" if LANG.code == "en" else "en"}">{ui["other"]}</a>
<button id="theme" title="{ui["theme_title"]}">&#9680; {ui["theme"]}</button></header>
<div class="layout"><aside>{sidebar_html.replace(f'href="{slug(title)}.html"', f'class="on" href="{slug(title)}.html"', 1)}</aside>
<main>{hero}{heading}{pager}<hr>
{body}
<hr>{pager}<footer>{ui["footer"]}</footer></main></div>
<script>for(const b of document.querySelectorAll('.copy'))b.dataset.done={ui["copied"]!r};{JS}</script></body></html>
"""


def build_language(code: str, out: pathlib.Path) -> Lang:
    global LANG
    LANG = Lang(code)
    out.mkdir(parents=True, exist_ok=True)
    sidebar = []
    group = None
    for lesson in LESSONS:
        if lesson.get("group") and lesson["group"] != group:
            group = lesson["group"]
            sidebar.append(f"<h4>{html.escape(LANG.t(group))}</h4>")
        sidebar.append(f'<a href="{slug(lesson["title"])}.html">{html.escape(LANG.t(lesson.get("menu", lesson["title"])))}</a>')
    sidebar_html = "\n".join(sidebar)
    for i, lesson in enumerate(LESSONS):
        names = [f"{slug(lesson['title'])}.html"]
        if lesson.get("hero"):
            names.insert(0, "index.html")
        for name in names:
            (out / name).write_text(page(lesson, i, LESSONS, sidebar_html, name), encoding="utf-8")
    return LANG


def main():
    check = "--check" in sys.argv
    if not EXE.exists():
        sys.exit(f"build clpp-boot first: {EXE}")
    out = pathlib.Path(tempfile.mkdtemp()) if check else HERE
    build_language("en", out)
    pt = build_language("pt", out / "pt")
    examples = sum(1 for lesson in LESSONS for b in lesson["blocks"] if b[0] in ("example", "error"))
    icon = ROOT / "editors" / "vscode" / "images" / "icon.png"
    if icon.exists():
        blue_icon(icon, out / "icon.png")
    print(f"{'checked' if check else 'built'} {len(LESSONS)} pages, {examples} examples run" + ("" if check else f" -> {out.relative_to(ROOT)}"))
    if pt.missing:
        print(f"pt: {len(pt.missing)} text(s) not translated yet (python docs/learn/build.py --todo)")
    if "--todo" in sys.argv:
        todo = I18N / "pt.todo.txt"
        todo.write_text("".join(f"@{k} {v}\n" for k, v in pt.missing.items()), encoding="utf-8")
        print(f"wrote {todo.relative_to(ROOT)}")
    if check:
        shutil.rmtree(out, ignore_errors=True)


if __name__ == "__main__":
    main()
    # The guide for AI assistants (llms-full.txt) must stay true too.
    import llms_check
    if llms_check.main():
        sys.exit(1)
