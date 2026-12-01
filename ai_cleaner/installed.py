"""Read-only snapshots of supported Windows uninstall registrations."""

import base64
import ctypes as c
import json
import os
import re
import subprocess
import sys
import winreg
from ctypes import wintypes as w
from dataclasses import dataclass
from pathlib import Path

from . import windows
from .catalog import FAMILY, package_product

ARP = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"
GUID = re.compile(r"\{[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\}", re.I | re.ASCII)
PACKAGE = re.compile(
    r"([A-Za-z0-9][A-Za-z0-9.-]{2,49})_[0-9]{1,5}(?:\.[0-9]{1,5}){3}_"
    r"(?:x86|x64|arm|arm64|neutral)_(?:[A-Za-z0-9.-]{0,30}|~)_([a-z0-9]{13})", re.ASCII,
)
REGISTRY = (
    ("machine64", winreg.HKEY_LOCAL_MACHINE, winreg.KEY_WOW64_64KEY),
    ("machine32", winreg.HKEY_LOCAL_MACHINE, winreg.KEY_WOW64_32KEY),
    ("user", winreg.HKEY_CURRENT_USER, winreg.KEY_WOW64_64KEY),
)
FIELDS = ("DisplayName", "Publisher", "DisplayVersion", "EstimatedSize", "InstallLocation",
          "UninstallString", "WindowsInstaller", "SystemComponent", "ParentKeyName", "ReleaseType")
system_directory = windows.bind(windows.kernel, "GetSystemDirectoryW", w.UINT, w.LPWSTR, w.UINT)
set_dll_directory = windows.bind(windows.kernel, "SetDllDirectoryW", w.BOOL, w.LPCWSTR)


@dataclass(frozen=True)
class App:
    key: tuple[str, str]
    name: str
    publisher: str
    version: str
    kind: str
    size: int | None = None
    location: str = ""
    command: str = ""
    family: str = ""
    full_name: str = ""
    protected: bool = False
    hidden: bool = False

    @property
    def scope(self):
        return "本机" if self.key[0].startswith("machine") else "当前用户"


@dataclass(frozen=True)
class Snapshot:
    apps: tuple[App, ...]
    issues: tuple[str, ...] = ()


def label(value):
    # Registry strings may contain line breaks, directional overrides or invalid Unicode.
    return "".join(ch if ch.isprintable() else " " for ch in value[:256]).strip() if isinstance(value, str) else ""


def registry_value(key, name):
    try:
        value, kind = winreg.QueryValueEx(key, name)
    except FileNotFoundError:
        return None
    if kind in {winreg.REG_SZ, winreg.REG_EXPAND_SZ, winreg.REG_DWORD}:
        return value
    return None


def read_desktop(source, parent, name):
    with winreg.OpenKey(parent, name) as key:
        values = {field: registry_value(key, field) for field in FIELDS}
    title = label(values["DisplayName"])
    location = values["InstallLocation"]
    command = values["UninstallString"]
    if not title and not isinstance(location, str):
        return None
    size = values["EstimatedSize"]
    return App(
        (source, name.casefold()), title, label(values["Publisher"]), label(values["DisplayVersion"]),
        "MSI" if values["WindowsInstaller"] == 1 else "Win32",
        size * 1024 if type(size) is int and size >= 0 else None,
        location if isinstance(location, str) else "", command if isinstance(command, str) else "",
        hidden=not title or values["SystemComponent"] == 1 or bool(values["ParentKeyName"])
        or label(values["ReleaseType"]).casefold() in {"update", "hotfix", "security update"},
    )


def desktop_snapshot():
    apps, issues = [], []
    for source, hive, view in REGISTRY:
        try:
            with winreg.OpenKey(hive, ARP, 0, winreg.KEY_READ | view) as parent:
                for index in range(winreg.QueryInfoKey(parent)[0]):
                    try:
                        app = read_desktop(source, parent, winreg.EnumKey(parent, index))
                        if app is not None:
                            apps.append(app)
                    except OSError:
                        issues.append(source)
        except FileNotFoundError:
            continue
        except OSError:
            issues.append(source)
    return Snapshot(tuple(apps), tuple(f"桌面注册表读取不完整（{source}）" for source in sorted(set(issues))))


def system_path():
    buffer = c.create_unicode_buffer(32768)
    count = system_directory(buffer, len(buffer))
    if not 0 < count < len(buffer):
        raise windows.Unsafe("无法定位 Windows 系统目录")
    return Path(buffer.value)


def start_process(executable, args, *, cwd, hidden=False, capture=False, extra_env=None):
    system = system_path()
    env = {name: value for name, value in os.environ.items()
           if name.upper() not in {"PATH", "PATHEXT", "PSMODULEPATH", "__COMPAT_LAYER", "COMSPEC"}}
    env.update(PATH=f"{system};{system.parent}", COMSPEC=str(system / "cmd.exe"))
    if extra_env:
        env.update(extra_env)
    # PyInstaller alters the process DLL search path. Restore the Windows default
    # for the spawned program, then restore the bundle's setting for this GUI.
    bundle = getattr(sys, "_MEIPASS", None)
    if bundle and not set_dll_directory(None):
        raise c.WinError(c.get_last_error())
    try:
        return subprocess.Popen(
            [str(executable), *args], executable=str(executable), cwd=cwd, env=env,
            creationflags=subprocess.CREATE_NO_WINDOW if hidden else 0,
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE if capture else subprocess.DEVNULL,
            stderr=subprocess.PIPE if capture else subprocess.DEVNULL,
        )
    finally:
        if bundle:
            set_dll_directory(bundle)


APPX_HEADER = r"""
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$ProgressPreference = 'SilentlyContinue'
Import-Module -Name (Join-Path $PSHOME 'Modules\Appx\Appx.psd1')
"""
APPX_LIST = """
$rows = @(Appx\\Get-AppxPackage -PackageTypeFilter Main,Bundle |
    Select-Object Name,Publisher,Version,PackageFamilyName,PackageFullName,
                  NonRemovable,IsFramework,IsResourcePackage,IsBundle,IsDevelopmentMode,PartiallyStaged)
Microsoft.PowerShell.Utility\\ConvertTo-Json -Compress -InputObject $rows
"""
APPX_REMOVE = """
Appx\\Remove-AppxPackage -Package $env:AI_CLEANER_PACKAGE -Confirm:$false
"""


def start_appx(script, package=None):
    system = system_path()
    powershell = system / "WindowsPowerShell" / "v1.0"
    env = {"PSModulePath": str(powershell / "Modules"), "AI_CLEANER_PACKAGE": package or ""}
    encoded = base64.b64encode((APPX_HEADER + script).encode("utf-16-le")).decode("ascii")
    return start_process(powershell / "powershell.exe",
                         ["-NoLogo", "-NoProfile", "-NonInteractive", "-EncodedCommand", encoded],
                         cwd=system, hidden=True, capture=True, extra_env=env)


def valid_package(full_name, family):
    match = PACKAGE.fullmatch(full_name)
    return bool(match and FAMILY.fullmatch(family)
                and f"{match[1]}_{match[2]}".casefold() == family.casefold())


def package_rows(rows):
    if not isinstance(rows, list):
        raise windows.Unsafe("MSIX 注册信息格式不符")
    families = {}
    for row in rows:
        if not isinstance(row, dict):
            raise windows.Unsafe("MSIX 注册信息格式不符")
        if row.get("IsFramework") or row.get("IsResourcePackage"):
            continue
        family, full_name = row.get("PackageFamilyName"), row.get("PackageFullName")
        if not isinstance(family, str) or not isinstance(full_name, str) or not valid_package(full_name, family):
            continue
        families.setdefault(family.casefold(), []).append(row)
    apps = []
    for key, rows in families.items():
        targets = [row for row in rows if row.get("IsBundle")] or rows
        row = targets[0]
        family, full_name = row["PackageFamilyName"], row["PackageFullName"]
        product = package_product(family)
        safe = len(targets) == 1 and all(row.get(flag) is False for flag in
                                         ("NonRemovable", "IsDevelopmentMode", "PartiallyStaged"))
        name = product.label if product.key != "msix" else label(row["Name"])
        apps.append(App(("msix", key), name, label(row["Publisher"]), full_name.split("_")[1], "MSIX",
                        family=family, full_name=full_name, protected=not safe))
    return tuple(apps)


def appx_snapshot():
    with start_appx(APPX_LIST) as child:
        try:
            output, _ = child.communicate(timeout=35)
        except subprocess.TimeoutExpired:
            child.kill()
            child.communicate()
            raise windows.Unsafe("读取 MSIX 注册超时") from None
        if child.returncode:
            raise windows.Unsafe(f"无法读取 MSIX 注册（退出代码 {child.returncode}）")
    return package_rows(json.loads(output.decode("utf-8-sig")))


def snapshot():
    desktop = desktop_snapshot()
    try:
        return Snapshot(desktop.apps + appx_snapshot(), desktop.issues)
    except (OSError, ValueError, KeyError, windows.Unsafe) as error:
        return Snapshot(desktop.apps, desktop.issues + (f"MSIX 列表不可用。{error}",))
