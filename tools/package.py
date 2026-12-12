"""Builds the players' download: dist/ssx3-port-<version>-<platform>.zip.

    python tools/package.py [--skip-build] [--target <triple>] [--allow-dirty]

Runs from Git Bash or PowerShell on Windows and from a shell on Linux and
macOS (Python 3.8+, Cargo; on Linux Bevy's system packages, see
.github/workflows/build.yml). `CARGO_TARGET_DIR` is honoured.

1. `cargo build --profile dist -p ssx3-game` (docs/install-plan.md, step 4).
2. THIRD-PARTY-NOTICES.txt from the dependency tree by cargo-about
   (tools/about/; installed into <target dir>/tools on first use, nothing
   system-wide).
3. README-player.txt (INSTALL.md as plain text) and the repository's licence
   file(s), if any.
4. Zipped under one folder, ssx3-port-<version>-<hash>/, into dist/, with a
   .sha256 beside it.

No game data goes in, ever: every file staged and every entry of the
finished zip is checked (names, extensions, sizes, magic numbers), and the
script fails if one looks like the disc's.
"""
import argparse
import hashlib
import os
import pathlib
import platform
import re
import shutil
import subprocess
import sys
import zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
CARGO_ABOUT = "0.9.2"
# What the zip may hold, beside the exe and LICENSE*/COPYING* files.
DOCS = {"README-player.txt", "THIRD-PARTY-NOTICES.txt"}
# The disc's kinds of file, and what tools make of them.
DATA_EXTENSIONS = {
    ".iso", ".bin", ".img", ".cue", ".mdf", ".nrg", ".chd", ".cso", ".big", ".ssb", ".ssh", ".sdh",
    ".bnk", ".mus", ".hdr", ".evt", ".dat", ".mpc", ".mpg", ".pss", ".ipu", ".wav", ".ogg", ".adl",
    ".elf", ".irx", ".cnf", ".lst", ".fsh", ".ps2", ".mem", ".sav", ".dds", ".tga", ".png", ".bmp",
    ".csv", ".nvm", ".rom", ".mec",
}
DATA_NAMES = re.compile(r"^(SLES_|SLUS_|SCES_|SCUS_|SYSTEM\.CNF|IOPRP|.*\.ROM\d*$)", re.I)
MAGICS = [
    (0, b"BIGF", "an EA BIG archive"),
    (0, b"BIG4", "an EA BIG archive"),
    (0, b"\x10\xfb", "RefPack-compressed data"),
    (0, b"SCHl", "an EA audio stream"),
    (0, b"SHPS", "an EA texture file"),
    (0, b"RIFF", "a RIFF file (WAV)"),
    (0, b"\x00\x00\x01\xba", "an MPEG program stream"),
    (0x8001, b"CD001", "an ISO 9660 image"),
    (0x9311, b"CD001", "a raw-sector CD image"),
]
DOC_LIMIT = 4 << 20       # a text file bigger than this is suspect
EXE_LIMIT = 400 << 20     # the exe: ~60-100 MB today


def run(cmd, **kw):
    print("+", " ".join(str(c) for c in cmd), flush=True)
    return subprocess.run(cmd, check=True, **kw)


def out(cmd):
    return subprocess.run(cmd, check=True, capture_output=True, text=True, cwd=ROOT).stdout.strip()


def platform_name(target):
    if target:
        arch = "arm64" if target.startswith("aarch64") else "x64"
        os_name = "windows" if "windows" in target else "macos" if "apple" in target else "linux"
    else:
        machine = platform.machine().lower()
        arch = "arm64" if machine in ("arm64", "aarch64") else "x64"
        os_name = {"Windows": "windows", "Darwin": "macos"}.get(platform.system(), "linux")
    return os_name, arch


def version():
    text = (ROOT / "crates" / "ssx3-game" / "Cargo.toml").read_text(encoding="utf-8")
    return re.search(r'^version\s*=\s*"([^"]+)"', text, re.M).group(1)


def looks_like_game_data(name, size, head, exe_name):
    """Why `name` (its size, its first 0x9400 bytes) looks like game data, or None."""
    base = name.rsplit("/", 1)[-1]
    if DATA_NAMES.match(base):
        return "named like the disc's files"
    ext = os.path.splitext(base)[1].lower()
    if ext in DATA_EXTENSIONS:
        return f"a {ext} file"
    # The PS2's executables are MIPS ELFs (e_machine 8); the Linux build of
    # the game is an ELF too, for x86-64 or AArch64.
    if head[:4] == b"\x7fELF" and head[18:20] == b"\x08\x00":
        return "starts as a MIPS ELF executable (the PS2's)"
    for at, magic, what in MAGICS:
        if head[at:at + len(magic)] == magic:
            return f"starts as {what}"
    if base == exe_name:
        return f"the exe is {size >> 20} MB" if size > EXE_LIMIT else None
    if base in DOCS or re.match(r"^(LICEN[CS]E|COPYING)", base, re.I):
        return f"{size >> 20} MB for a text file" if size > DOC_LIMIT else None
    return "not one of the package's files"


def check_folder(folder, exe_name):
    bad = []
    for p in sorted(folder.rglob("*")):
        if p.is_file():
            with open(p, "rb") as f:
                head = f.read(0x9400)
            why = looks_like_game_data(p.name, p.stat().st_size, head, exe_name)
            if why:
                bad.append(f"{p.relative_to(folder)}: {why}")
    return bad


def check_zip(path, exe_name):
    bad = []
    with zipfile.ZipFile(path) as z:
        for info in z.infolist():
            if info.is_dir():
                continue
            with z.open(info) as f:
                head = f.read(0x9400)
            why = looks_like_game_data(info.filename, info.file_size, head, exe_name)
            if why:
                bad.append(f"{info.filename}: {why}")
    return bad


def markdown_to_text(md):
    """INSTALL.md as plain text: links as `text (url)`, no emphasis marks."""
    text = re.sub(r"\[([^\]]+)\]\(([^)]+)\)", r"\1 (\2)", md)
    text = re.sub(r"\*\*([^*]+)\*\*", r"\1", text)
    text = re.sub(r"(?<![\w*])\*([^*\n]+)\*(?![\w*])", r"\1", text)
    text = text.replace("`", "")
    lines = []
    for line in text.splitlines():
        m = re.match(r"^(#+)\s+(.*)$", line)
        if m:
            title = m.group(2)
            rule = "=" if len(m.group(1)) == 1 else "-"
            lines += [title, rule * len(title)]
        else:
            lines.append(line)
    return "\r\n".join(lines).strip() + "\r\n"


def cargo_about(target_dir):
    found = shutil.which("cargo-about")
    if found:
        return found
    root = target_dir / "tools"
    exe = root / "bin" / ("cargo-about.exe" if os.name == "nt" else "cargo-about")
    if not exe.exists():
        run(["cargo", "install", "cargo-about", "--version", CARGO_ABOUT, "--features", "cli", "--locked",
             "--root", str(root)], env={**os.environ, "CARGO_TARGET_DIR": str(target_dir / "tools-build")})
    return str(exe)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--skip-build", action="store_true", help="package the dist exe already built")
    ap.add_argument("--target", help="a target triple to build for (default: this machine)")
    ap.add_argument("--allow-dirty", action="store_true", help="package uncommitted changes (marked -dirty)")
    args = ap.parse_args()

    os_name, arch = platform_name(args.target)
    ver = version()
    short = out(["git", "rev-parse", "--short", "HEAD"])
    if out(["git", "status", "--porcelain", "--untracked-files=no"]):
        if not args.allow_dirty:
            sys.exit("uncommitted changes: commit them, or pass --allow-dirty")
        short += "-dirty"
    target_dir = pathlib.Path(os.environ.get("CARGO_TARGET_DIR") or ROOT / "target")
    if not target_dir.is_absolute():
        target_dir = ROOT / target_dir
    exe_name = "ssx3-game.exe" if os_name == "windows" else "ssx3-game"
    exe = target_dir / (args.target or "") / "dist" / exe_name

    if not args.skip_build:
        cmd = ["cargo", "build", "--profile", "dist", "-p", "ssx3-game", "--locked"]
        if args.target:
            cmd += ["--target", args.target]
        run(cmd, cwd=ROOT)
    if not exe.exists():
        sys.exit(f"no exe at {exe}")

    dist = ROOT / "dist"
    name = f"ssx3-port-{ver}-{os_name}-{arch}"
    folder = f"ssx3-port-{ver}-{short}"
    stage = dist / "stage" / folder
    if stage.parent.exists():
        shutil.rmtree(stage.parent)
    stage.mkdir(parents=True)

    shutil.copy2(exe, stage / exe_name)
    (stage / "README-player.txt").write_text(
        f"SSX 3 port {ver} ({short}), {os_name} {arch}\r\n\r\n"
        + markdown_to_text((ROOT / "INSTALL.md").read_text(encoding="utf-8")), encoding="utf-8", newline="")
    licences = [p for p in ROOT.iterdir() if p.is_file() and re.match(r"^(LICEN[CS]E|COPYING)", p.name, re.I)]
    for p in licences:
        shutil.copy2(p, stage / p.name)
    if not licences:
        print("warning: the repository has no LICENSE file; the package carries none (PLAN.md, Licensing)",
              file=sys.stderr)
    run([cargo_about(target_dir), "generate", "-c", str(ROOT / "tools/about/about.toml"),
         "-m", str(ROOT / "crates/ssx3-game/Cargo.toml"), str(ROOT / "tools/about/about.hbs"),
         "-o", str(stage / "THIRD-PARTY-NOTICES.txt")], cwd=ROOT)
    # The fonts the exe embeds (crisp-ui's font option, crates/ssx3-mods/assets/fonts):
    # their licences after the crates'.
    with open(stage / "THIRD-PARTY-NOTICES.txt", "a", encoding="utf-8", newline="") as notices:
        for licence in sorted((ROOT / "crates/ssx3-mods/assets/fonts").glob("OFL-*.txt")):
            face = licence.stem[len("OFL-"):]
            notices.write(f"\r\n\r\n==== Font: {face} (embedded; crisp-ui's font option and the map editor), SIL Open Font License 1.1 ====\r\n\r\n")
            notices.write(licence.read_text(encoding="utf-8").replace("\r\n", "\n").replace("\n", "\r\n"))

    bad = check_folder(stage, exe_name)
    if bad:
        sys.exit("refusing to package, these look like game data:\n  " + "\n  ".join(bad))

    zip_path = dist / f"{name}.zip"
    zip_path.unlink(missing_ok=True)
    with zipfile.ZipFile(zip_path, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for p in sorted(stage.iterdir()):
            info = zipfile.ZipInfo.from_file(p, f"{folder}/{p.name}")
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = (0o100755 if p.name == exe_name else 0o100644) << 16
            with open(p, "rb") as f:
                z.writestr(info, f.read(), compresslevel=9)
    bad = check_zip(zip_path, exe_name)
    if bad:
        zip_path.unlink()
        sys.exit("refusing the zip, these look like game data:\n  " + "\n  ".join(bad))
    shutil.rmtree(stage.parent)

    digest = hashlib.sha256(zip_path.read_bytes()).hexdigest()
    (dist / f"{name}.zip.sha256").write_text(f"{digest}  {zip_path.name}\n", encoding="utf-8")
    with zipfile.ZipFile(zip_path) as z:
        for info in z.infolist():
            print(f"  {info.file_size:>12,}  {info.compress_size:>12,}  {info.filename}")
    print(f"{zip_path} ({zip_path.stat().st_size:,} bytes), sha256 {digest}")


if __name__ == "__main__":
    main()
