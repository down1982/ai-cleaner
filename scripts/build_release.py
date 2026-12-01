"""Build an allowlisted Windows release bundle and a SHA-256 sidecar."""

import argparse
import hashlib
import os
import re
import runpy
import subprocess
import sys
import zipfile
from importlib.metadata import distribution
from pathlib import Path
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parent.parent
VERSION = runpy.run_path(ROOT / "ai_cleaner" / "__init__.py")["VERSION"]
BUNDLE = "AI-Cleaner"
EXE = "AI-Cleaner.exe"
GUI = "AI-Cleaner-GUI.exe"
RUNTIME = {
    "base_library.zip", "libcrypto-3.dll", "libffi-8.dll", "libssl-3.dll", "python314.dll",
    "pyexpat.pyd", "select.pyd", "unicodedata.pyd", "vcruntime140.dll", "vcruntime140_1.dll", "zlib1.dll",
    "_asyncio.pyd", "_multiprocessing.pyd", "_overlapped.pyd", "_queue.pyd",
    "_bz2.pyd", "_ctypes.pyd", "_decimal.pyd", "_hashlib.pyd", "_lzma.pyd", "_socket.pyd",
    "_ssl.pyd", "_tkinter.pyd", "_uuid.pyd", "_wmi.pyd", "_zstd.pyd",
}
REQUIRED = {EXE, GUI, "_internal/base_library.zip", "_internal/python314.dll", "_internal/_ctypes.pyd",
            "_internal/_tkinter.pyd"}
DOCS = {"README.md", "LICENSE", "LICENSE-Python.txt", "LICENSE-PyInstaller.txt",
        "LICENSE-Tcl.txt", "LICENSE-Tk.txt"}
ALLOWED = {EXE, GUI, *DOCS, *(f"_internal/{name}" for name in RUNTIME)}
TCL8 = {"_internal/tcl86t.dll", "_internal/tk86t.dll",
        "_internal/_tcl_data/init.tcl", "_internal/_tk_data/tk.tcl"}
TCL9 = {"_internal/tcl90.dll", "_internal/tcl9tk90.dll", "_internal/libtommath.dll"}
TCL9_NOTICE = "LICENSE-LibTomMath.txt"


def tcl_resource(name):
    if name in {"_internal/_tcl_data/tclindex", "_internal/_tk_data/tclindex",
                "_internal/_tk_data/images/readme"}:
        return True
    parts = name.split("/")
    if len(parts) < 3 or parts[0] != "_internal" or parts[1] not in {"_tcl_data", "_tk_data", "tcl8"}:
        return False
    if not all(re.fullmatch(r"[a-z0-9_.+()-]+", part) and not os.path.isreserved(part)
               for part in parts[2:]):
        return False
    if parts[2] == "tzdata" and parts[1] == "_tcl_data":
        return len(parts) >= 4 and all(re.fullmatch(r"[a-z0-9_+-]+", part) for part in parts[3:])
    return parts[-1].endswith((".tcl", ".enc", ".msg", ".tm", ".gif", ".eps", ".terms"))


def inspect_names(names, packaged):
    actual = {name.lower() for name in names}
    allowed = {name.lower() for name in ALLOWED}
    required = {name.lower() for name in REQUIRED}
    if packaged:
        required |= {name.lower() for name in DOCS}
    if actual & TCL9:
        # Current CPython Tcl/Tk 9 DLLs embed their script libraries.
        required |= TCL9
        allowed |= TCL9 | {TCL9_NOTICE.lower()}
        if packaged:
            required.add(TCL9_NOTICE.lower())
    else:
        required |= TCL8
        allowed |= TCL8 | {name for name in actual if tcl_resource(name)}
    if len(actual) != len(names) or not required <= actual <= allowed:
        raise SystemExit(f"发布包清单不符。缺少 {required - actual}，存在额外条目 {actual - allowed}")


def inspect_zip(path):
    with zipfile.ZipFile(path) as release:
        names = release.namelist()
        prefix = f"{BUNDLE}/"
        if any(info.orig_filename != info.filename or not info.filename.startswith(prefix)
               or "\\" in info.filename for info in release.infolist()):
            raise SystemExit("发布包根目录不符")
        inspect_names([name.removeprefix(prefix) for name in names], packaged=True)
        if release.testzip() is not None:
            raise SystemExit("发布包 CRC 校验失败")
    print(f"发布包清单与 CRC 校验通过，共 {len(names)} 个条目")


def is_inbox_windows_library(name):
    # Windows 10 and later provide the UCRT and API-set contracts in the OS.
    # https://learn.microsoft.com/en-us/cpp/windows/universal-crt-deployment
    name = name.lower()
    return name == "_internal/ucrtbase.dll" or (
        name.startswith(("_internal/api-ms-win-core-", "_internal/api-ms-win-crt-"))
        and name.endswith(".dll")
        and name.count("/") == 1
    )


def build(output):
    from PyInstaller.utils.hooks.tcl_tk import tcltk_info

    output.mkdir(parents=True, exist_ok=True)
    release_path = output / f"{BUNDLE}-{VERSION}-windows-x64.zip"
    with TemporaryDirectory(prefix="ai-cleaner-package-") as temporary:
        work = Path(temporary)
        child_env = {**os.environ, "PYINSTALLER_CONFIG_DIR": str(work / "cache")}
        subprocess.run(
            [sys.executable, "-I", "-m", "PyInstaller", "--noconfirm", "--clean",
             "--distpath", str(work / "dist"), "--workpath", str(work / "build"),
             str(ROOT / "scripts" / "windows.spec")],
            check=True, cwd=ROOT, env=child_env,
        )
        bundle = work / "dist" / BUNDLE
        runtime_files = {path.relative_to(bundle).as_posix(): path
                         for path in bundle.rglob("*") if path.is_file()}
        runtime_files = {name: path for name, path in runtime_files.items()
                         if not is_inbox_windows_library(name)}
        inspect_names(list(runtime_files), packaged=False)
        expected_tcl = {f"_internal/{Path(name).as_posix()}": Path(source)
                        for name, source, _ in tcltk_info.data_files}
        bundled_tcl = {name: path for name, path in runtime_files.items() if tcl_resource(name.lower())}
        if (bundled_tcl.keys() != expected_tcl.keys()
                or any(path.read_bytes() != expected_tcl[name].read_bytes()
                       for name, path in bundled_tcl.items())):
            raise SystemExit("Tcl/Tk 文件与构建环境清单不符")
        installer = distribution("pyinstaller")
        installer_notice = next(path for path in installer.files if path.name == "COPYING.txt")
        docs = {
            "README.md": ROOT / "README.md",
            "LICENSE": ROOT / "LICENSE",
            "LICENSE-Python.txt": Path(sys.base_prefix) / "LICENSE.txt",
            "LICENSE-PyInstaller.txt": installer.locate_file(installer_notice),
            "LICENSE-Tcl.txt": ROOT / "scripts" / "LICENSE-Tcl.txt",
            "LICENSE-Tk.txt": ROOT / "scripts" / "LICENSE-Tk.txt",
        }
        if TCL9 <= runtime_files.keys():
            docs[TCL9_NOTICE] = ROOT / "scripts" / TCL9_NOTICE
        with zipfile.ZipFile(release_path, "w", zipfile.ZIP_DEFLATED) as release:
            for name, path in sorted({**runtime_files, **docs}.items()):
                release.write(path, f"{BUNDLE}/{name}")
        package_smoke(release_path, work / "smoke")
    with release_path.open("rb") as file:
        digest = hashlib.file_digest(file, "sha256").hexdigest()
    release_path.with_name(f"{release_path.name}.sha256").write_text(
        f"{digest}  {release_path.name}\n", encoding="ascii", newline="\n",
    )


def package_smoke(release_path, output):
    inspect_zip(release_path)
    with zipfile.ZipFile(release_path) as release:
        release.extractall(output)
    executable = output / BUNDLE / EXE
    version = subprocess.check_output([str(executable), "--version"], text=True).strip()
    if version != f"AI Cleaner {VERSION}":
        raise SystemExit(f"发布程序版本不符 {version}")
    subprocess.run([str(executable), "self-test"], check=True, cwd=output, timeout=60)
    report = output / "gui-smoke.txt"
    gui = subprocess.run([str(output / BUNDLE / GUI), "--self-test", str(report)], cwd=output, timeout=90)
    result = report.read_text(encoding="utf-8").strip() if report.is_file() else "无界面冒烟报告"
    print(result)
    if gui.returncode or result != "GUI synthetic smoke passed":
        raise SystemExit("发布包图形界面冒烟测试失败")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, default=ROOT / "dist")
    parser.add_argument("--tag")
    parser.add_argument("--check", type=Path)
    args = parser.parse_args()
    if args.tag and args.tag != f"v{VERSION}":
        parser.error(f"标签必须与程序版本对应 v{VERSION}")
    if sys.platform != "win32" or sys.version_info[:2] != (3, 14) or sys.maxsize <= 2**32:
        parser.error("构建需要 x64 Windows 和 64 位 Python 3.14")
    if args.check:
        with TemporaryDirectory(prefix="ai-cleaner-release-check-") as temporary:
            package_smoke(args.check.resolve(), Path(temporary))
    else:
        build(args.output.resolve())


if __name__ == "__main__":
    main()
