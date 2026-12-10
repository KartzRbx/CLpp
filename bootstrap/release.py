"""Builds the download for this platform: dist/clpp-<version>-<platform>.zip

    python bootstrap/release.py

Build the binaries first (cargo build --release --manifest-path bootstrap/Cargo.toml).
The zip holds a folder that works anywhere:

    clpp-<version>-<platform>/
        bin/<platform>/clpp-boot, clpp-vm   (put this folder on PATH)
        compiler/                           (the compiler in CL++, used by `build`)
        std/                                (the standard library in CL++)
        README.md, LICENSE

clpp-boot finds compiler/ and std/ going up from bin/<platform>, as it does in
the VS Code extension.
"""

import pathlib
import platform
import re
import sys
import zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent


def target():
    system = {"win32": "windows", "darwin": "macos"}.get(sys.platform, "linux")
    machine = platform.machine().lower()
    arch = "arm64" if machine in ("arm64", "aarch64") else "x64"
    return f"{system}-{arch}"


def main():
    version = re.search(r'^version = "([^"]+)"', (ROOT / "bootstrap" / "Cargo.toml").read_text(encoding="utf-8"), re.M).group(1)
    platform_id = target()
    exe = ".exe" if sys.platform == "win32" else ""
    binaries = [ROOT / "bootstrap" / "target" / "release" / f"{name}{exe}" for name in ("clpp-boot", "clpp-vm")]
    missing = [str(b) for b in binaries if not b.exists()]
    if missing:
        sys.exit("build the binaries first, missing: " + ", ".join(missing))

    top = f"clpp-{version}-{platform_id}"
    out = ROOT / "dist" / f"{top}.zip"
    out.parent.mkdir(exist_ok=True)
    count = 0
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for b in binaries:
            info = zipfile.ZipInfo.from_file(b, f"{top}/bin/{platform_id}/{b.name}")
            info.external_attr = 0o755 << 16  # keep the executable bit on Linux and macOS
            info.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(info, b.read_bytes())
            count += 1
        for p in sorted((ROOT / "src").rglob("*.clp")):
            z.write(p, f"{top}/compiler/{p.relative_to(ROOT / 'src').as_posix()}")
            count += 1
        for p in sorted(q for q in (ROOT / "std").rglob("*") if q.suffix in (".clp", ".txt")):
            z.write(p, f"{top}/std/{p.relative_to(ROOT / 'std').as_posix()}")
            count += 1
        for name in ("README.md", "LICENSE"):
            z.write(ROOT / name, f"{top}/{name}")
            count += 1
    size = out.stat().st_size / 1024 / 1024
    print(f"wrote {out.relative_to(ROOT)} ({count} files, {size:.1f} MB)")


if __name__ == "__main__":
    main()
