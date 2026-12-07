"""Builds the interpreter for the browser and writes docs/learn/clpp-wasm.js.

    python docs/learn/playground/build_wasm.py

Needs the target: rustup target add wasm32-unknown-unknown. The wasm is kept
as base64 in a .js file so the playground also works from file:// pages.
"""
import base64
import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent.parent
CRATE = ROOT / "bootstrap" / "wasm"
OUT = HERE.parent / "clpp-wasm.js"

toolchain = ["+stable-x86_64-pc-windows-gnu"] if sys.platform == "win32" else []
subprocess.run(["cargo", *toolchain, "build", "--release", "--target", "wasm32-unknown-unknown"], cwd=CRATE, check=True)
wasm = (CRATE / "target" / "wasm32-unknown-unknown" / "release" / "clpp_wasm.wasm").read_bytes()
OUT.write_text(
    "// The CL++ interpreter (bootstrap/wasm) as WebAssembly, base64. Made by\n"
    "// docs/learn/playground/build_wasm.py; do not edit.\n"
    f'self.CLPP_WASM = "{base64.b64encode(wasm).decode()}";\n',
    encoding="utf-8",
)
print(f"wrote {OUT.relative_to(ROOT)} ({len(wasm) // 1024} KB of wasm)")
