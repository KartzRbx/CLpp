"""Runs every ```clpp block of llms-full.txt with clpp-boot: each must type
check and run without an error, so the guide for AI assistants stays true.

    python docs/learn/llms_check.py
"""
import pathlib
import re
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
EXE = ROOT / "bootstrap" / "target" / "release" / ("clpp-boot.exe" if sys.platform == "win32" else "clpp-boot")


def main() -> int:
    text = (HERE / "llms-full.txt").read_text(encoding="utf-8")
    blocks = re.findall(r"```clpp\n(.*?)```", text, re.S)
    failed = 0
    with tempfile.TemporaryDirectory() as tmp:
        for i, code in enumerate(blocks, 1):
            source = pathlib.Path(tmp) / f"block{i}.clp"
            source.write_text(code, encoding="utf-8")
            run = subprocess.run([str(EXE), str(source)], capture_output=True, text=True, encoding="utf-8")
            if run.returncode != 0:
                failed += 1
                first = code.strip().splitlines()[0]
                print(f"FAIL block {i} ({first}):\n{run.stderr.strip()}\n")
    print(f"{len(blocks) - failed} of {len(blocks)} blocks of llms-full.txt run")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
