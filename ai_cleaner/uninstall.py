"""Conservative launch plans, post-uninstall detection and residue ownership."""

import ctypes as c
import json
import os
import re
from contextlib import ExitStack, contextmanager
from ctypes import wintypes as w
from dataclasses import dataclass
from pathlib import Path
from uuid import UUID, uuid4

from . import installed, windows
from .catalog import FAMILY, PRODUCTS, package_product
from .cleaner import Cleaner, PackageActive

MSI = c.WinDLL("msi", winmode=0x800)
TRUST = c.WinDLL("wintrust", winmode=0x800)
SECURITY = c.WinDLL("advapi32", use_last_error=True, winmode=0x800)
CRYPT = c.WinDLL("crypt32", winmode=0x800)
msi_info = windows.bind(MSI, "MsiGetProductInfoExW", w.UINT, w.LPCWSTR, w.LPCWSTR,
                        w.DWORD, w.LPCWSTR, w.LPWSTR, c.POINTER(w.DWORD))
open_token = windows.bind(SECURITY, "OpenProcessToken", w.BOOL, w.HANDLE, w.DWORD, c.POINTER(w.HANDLE))
token_info = windows.bind(SECURITY, "GetTokenInformation", w.BOOL, w.HANDLE, c.c_int,
                          c.c_void_p, w.DWORD, c.POINTER(w.DWORD))
current_process = windows.bind(windows.kernel, "GetCurrentProcess", w.HANDLE)
final_path = windows.bind(windows.kernel, "GetFinalPathNameByHandleW", w.DWORD, w.HANDLE,
                          w.LPWSTR, w.DWORD, w.DWORD)
verify_trust = windows.bind(TRUST, "WinVerifyTrust", w.LONG, w.HWND, c.c_void_p, c.c_void_p)
trust_provider = windows.bind(TRUST, "WTHelperProvDataFromStateData", c.c_void_p, w.HANDLE)
trust_signer = windows.bind(TRUST, "WTHelperGetProvSignerFromChain", c.c_void_p,
                            c.c_void_p, w.DWORD, w.BOOL, w.DWORD)
cert_name = windows.bind(CRYPT, "CertGetNameStringW", w.DWORD, c.c_void_p, w.DWORD, w.DWORD,
                         c.c_void_p, w.LPWSTR, w.DWORD)
UNINSTALLER = re.compile(r"(?:uninstall(?:er)?|uninst|unins[0-9]{3})\.exe", re.I | re.ASCII)
SHARED = frozenset({"common files", "windowsapps", "modifiablewindowsapps", "windows", "windowspowershell",
                    "windows defender", "windows defender advanced threat protection", "windows nt",
                    "microsoft", "microsoft shared", "microsoft office", "internet explorer",
                    "reference assemblies", "msbuild", "dotnet", "windows kits", "windows security"})
RESTART_RECORD = re.compile(r"[0-9a-f]{32}\.json")
RESTART_MESSAGE = "卸载程序报告需要重启。请重启后打开 AI Cleaner 并刷新。"


class TrustFile(c.Structure):
    _fields_ = [("size", w.DWORD), ("path", w.LPCWSTR), ("handle", w.HANDLE), ("subject", c.c_void_p)]


class TrustData(c.Structure):
    _fields_ = [
        ("size", w.DWORD), ("policy", c.c_void_p), ("client", c.c_void_p), ("ui", w.DWORD),
        ("revocation", w.DWORD), ("choice", w.DWORD), ("file", c.POINTER(TrustFile)),
        ("action", w.DWORD), ("state", w.HANDLE), ("url", w.LPWSTR), ("flags", w.DWORD),
        ("context", w.DWORD), ("signature_settings", c.c_void_p),
    ]


class TrustCertificate(c.Structure):
    _fields_ = [("size", w.DWORD), ("certificate", c.c_void_p)]


trust_certificate = windows.bind(TRUST, "WTHelperGetProvCertFromChain", c.POINTER(TrustCertificate),
                                 c.c_void_p, w.DWORD)


@dataclass(frozen=True)
class Plan:
    app: installed.App
    kind: str
    target: str
    reason: str = ""
    stamp: tuple = ()


@dataclass(frozen=True)
class UninstallResult:
    state: str
    message: str
    backup: Path | None = None


@dataclass(frozen=True)
class Residue:
    name: str
    owner: str
    size: int | None
    selectable: bool
    reason: str = ""


@dataclass(frozen=True)
class Preview:
    title: str
    root: Path | None
    rows: tuple[Residue, ...] = ()
    product: object = None
    signature: tuple | None = None
    message: str = ""


def require_standard_user():
    token = w.HANDLE()
    if not open_token(current_process(), 0x0008, c.byref(token)):  # TOKEN_QUERY
        raise c.WinError(c.get_last_error())
    try:
        elevated, size = w.DWORD(), w.DWORD()
        if not token_info(token, 20, c.byref(elevated), c.sizeof(elevated), c.byref(size)):  # TokenElevation
            raise c.WinError(c.get_last_error())
    finally:
        windows.close_handle(token)
    if elevated.value:
        raise windows.Unsafe("请退出后以普通用户身份重新打开 AI Cleaner")


def msi_property(code, context, name):
    value = c.create_unicode_buffer(1024)
    size = w.DWORD(len(value))
    result = msi_info(code, None, context, name, value, c.byref(size))
    if result in {1605, 1608}:  # unknown product or property
        return None
    if result:
        raise c.WinError(result)
    return value.value


def msi_contexts(code):
    return [context for context in (1, 2, 4) if msi_property(code, context, "State") == "5"]


def msi_code(app):
    code = app.key[1].upper()
    if not installed.GUID.fullmatch(code):
        raise windows.Unsafe("无效的 MSI 产品代码")
    contexts = msi_contexts(code)
    scopes = {4} if app.scope == "本机" else {1, 2}
    if (len(contexts) != 1 or contexts[0] not in scopes
            or installed.label(msi_property(code, contexts[0], "InstalledProductName")) != app.name):
        raise windows.Unsafe("无法将 Windows Installer 产品与所选项唯一匹配")
    return code


def local_path(value):
    # Parse before pathlib can collapse dot components or separators.
    if not re.fullmatch(r"[A-Za-z]:\\[^/]+", value) or len(value) >= 260:
        raise windows.Unsafe("路径不是受支持的本地绝对路径")
    for name in value[3:].removesuffix("\\").split("\\"):
        windows.check_name(name)
        if not name.isprintable() or any(ch in name for ch in "%$"):
            raise windows.Unsafe("路径包含展开符号或控制字符")
    return Path(value)


def desktop_roots(local):
    program_folders = ("905e63b6-c1bf-494e-b29c-65b732d3d21a", "7c5a40ef-a0fb-4bfc-874a-c0f2e0b9fa8e")
    return (*[windows.folder_path(identifier) for identifier in program_folders], local / "Programs")


def desktop_location(value, roots):
    path = local_path(value)
    for root in roots:
        if path != root and path.is_relative_to(root):
            if path.relative_to(root).parts[0].casefold() not in SHARED:
                return path
            break
    raise windows.Unsafe("目录不在受支持的应用位置内，或位于共享位置")


def vendor_path(app, roots):
    raw = app.command.strip()
    if raw.startswith('"') and raw.endswith('"') and raw.count('"') == 2:
        raw = raw[1:-1]
    elif '"' in raw or any(ch.isspace() for ch in raw):
        raise windows.Unsafe("卸载入口包含参数或路径引号不明确")
    if raw.endswith("\\"):
        raise windows.Unsafe("卸载入口必须指向文件")
    executable = local_path(raw)
    location = desktop_location(app.location, roots)
    if not UNINSTALLER.fullmatch(executable.name) or not executable.is_relative_to(location):
        raise windows.Unsafe("无法将独立卸载程序与应用安装目录匹配")
    return executable


def verified_publisher(path, handle):
    action = (c.c_char * 16).from_buffer_copy(UUID("00aac56b-cd44-11d0-8cc2-00c04fc295ee").bytes_le)
    file = TrustFile(c.sizeof(TrustFile), str(path), handle, None)
    data = TrustData(size=c.sizeof(TrustData), ui=2, choice=1, file=c.pointer(file),
                     action=1, flags=0x1000 | 0x80 | 0x2000)
    try:
        if verify_trust(w.HWND(windows.INVALID_HANDLE), action, c.byref(data)) != 0:
            return ""
        provider = trust_provider(data.state)
        signer = trust_signer(provider, 0, False, 0) if provider else None
        certificate = trust_certificate(signer, 0) if signer else None
        if certificate:
            name = c.create_unicode_buffer(512)
            length = cert_name(certificate.contents.certificate, 4, 0, None, name, len(name))
            if 1 < length < len(name):
                return installed.label(name.value)
        return ""
    finally:
        data.action = 2  # WTD_STATEACTION_CLOSE
        verify_trust(w.HWND(windows.INVALID_HANDLE), action, c.byref(data))


def exact_path(path, handle):
    buffer = c.create_unicode_buffer(32768)
    length = final_path(handle, buffer, len(buffer), 0)
    if not 0 < length < len(buffer) or buffer.value.casefold() != windows.extended(path).casefold():
        raise windows.Unsafe("无法确认文件或目录的实际路径")


@contextmanager
def pinned_vendor(path, publisher):
    with ExitStack() as stack:
        parent = windows.pin_path(stack, path.parent)
        _, handle, stamp = stack.enter_context(windows.open_file(parent, path))
        exact_path(path, handle)
        windows.check_streams(handle, path)
        signer = verified_publisher(path, handle)
        if not signer or signer.casefold() != publisher.casefold():
            raise windows.Unsafe("无法验证卸载程序的签名与登记发布者一致")
        yield stamp


def desktop_size(path):
    # Measure only ordinary files under the exact pinned directory. Fail closed
    # and show an unknown size when the bounded scan cannot account for all data.
    seen = 0

    def measure(parent, directory, depth):
        nonlocal seen
        if depth > 16:
            raise windows.Unsafe("目录深度超出预览限制")
        size = 0
        for name, attrs in windows.directory_entries(parent):
            seen += 1
            entry = directory / name
            if seen > 4096 or attrs & windows.UNSAFE_ATTRIBUTES:
                raise windows.Unsafe("存在路径异常或超过预览限制")
            if attrs & windows.DIRECTORY:
                with windows.pin_directory(parent, entry) as (handle, _):
                    size += measure(handle, entry, depth + 1)
            else:
                with windows.open_file(parent, entry) as (_, _, stamp):
                    size += stamp[3]
        return size

    with ExitStack() as stack:
        parent = windows.pin_path(stack, path)
        exact_path(path, parent)
        return measure(parent, path, 0)


class Uninstaller:
    def __init__(self, local=None):
        self.cleaner = Cleaner(windows.local_appdata() if local is None else local)

    def snapshot(self):
        return installed.snapshot()

    def prepare(self, app):
        require_standard_user()
        system = installed.system_path()
        current = self.snapshot() if app.family else installed.desktop_snapshot()
        if app.hidden or app not in current.apps:
            raise windows.Unsafe("所选安装项已经变化，请刷新列表")
        if app.family:
            if app.protected or not installed.valid_package(app.full_name, app.family):
                raise windows.Unsafe("Windows 未将此 MSIX 标为受支持的可卸载项")
            return Plan(app, "msix", app.full_name)
        try:
            if app.kind == "MSI":
                return Plan(app, "msi", msi_code(app))
            path = vendor_path(app, desktop_roots(self.cleaner.local))
            with pinned_vendor(path, app.publisher) as stamp:
                return Plan(app, "vendor", str(path), stamp=stamp)
        except (OSError, windows.Unsafe) as error:
            return Plan(app, "settings", str(system / "appwiz.cpl"), str(error))

    def registration_present(self, app):
        if app.family:
            return windows.package_registered(app.family)
        if app.kind == "MSI" and installed.GUID.fullmatch(app.key[1]) and msi_contexts(app.key[1].upper()):
            return True
        current = installed.desktop_snapshot()
        if current.issues:
            raise windows.Unsafe("桌面注册表读取不完整，无法确认卸载状态")
        return any(row.key == app.key for row in current.apps)

    def uninstall(self, plan):
        if self.prepare(plan.app) != plan:
            raise windows.Unsafe("确认后卸载入口发生变化，请刷新重试")
        app = plan.app
        system = installed.system_path()
        backup = None
        if plan.kind == "msix":
            product = package_product(app.family)
            if product.key in PRODUCTS:
                backup = self.cleaner.backup(product)
                if self.prepare(app) != plan:
                    raise windows.Unsafe(f"备份后安装状态发生变化。已校验备份 {backup or '无'}")
        try:
            if plan.kind == "settings":
                return self.open_desktop_settings()
            if plan.kind == "vendor":
                path = Path(plan.target)
                with pinned_vendor(path, app.publisher) as stamp:
                    if stamp != plan.stamp:
                        raise windows.Unsafe("确认后卸载文件发生变化")
                    child = installed.start_process(path, [], cwd=path.parent)
            elif plan.kind == "msi":
                if msi_code(app) != plan.target:
                    raise windows.Unsafe("确认后 MSI 注册发生变化")
                child = installed.start_process(system / "msiexec.exe", ["/x", plan.target, "/norestart"], cwd=system)
            else:
                child = installed.start_appx(installed.APPX_REMOVE, plan.target)
            with child:
                child.communicate()
        except OSError as error:
            hint = " 可在 Windows 卸载列表继续。" if not app.family else ""
            return UninstallResult("failed", f"无法启动或等待卸载程序。{error}{hint}", backup)
        return self.result(app, child.returncode, backup)

    def open_desktop_settings(self):
        require_standard_user()
        system = installed.system_path()
        child = installed.start_process(system / "control.exe", [str(system / "appwiz.cpl")], cwd=system)
        # Control Panel may stay open. Its lifetime is unrelated to the selected application.
        code = child.poll()
        if code not in {None, 0}:
            raise windows.Unsafe(f"无法打开 Windows 卸载列表（退出代码 {code}）")
        return UninstallResult("external", "已打开 Windows 卸载列表。完成后返回并刷新。")

    def result(self, app, code, backup=None):
        if code in {1223, 1602}:
            return UninstallResult("cancelled", "卸载程序报告已取消。", backup)
        if code in {1641, 3010}:
            message = RESTART_MESSAGE
            try:
                self.remember_restart(app)
            except (OSError, windows.Unsafe) as error:
                message += f" 无法保存重启后的复核记录。{error}"
            return UninstallResult("restart", message, backup)
        if code != 0:
            return UninstallResult("failed", f"卸载程序返回失败代码 {code}。", backup)
        try:
            if self.registration_present(app):
                return UninstallResult("pending", "卸载入口已退出，安装记录仍在。完成后请刷新。", backup)
        except (OSError, windows.Unsafe) as error:
            return UninstallResult("pending", f"暂时无法核对安装状态。{error}", backup)
        message = "已确认当前用户的软件包注册消失。" if app.family else "已确认所选 Windows 卸载登记消失。"
        return UninstallResult("removed", message, backup)

    def remember_restart(self, app):
        # Keep only the identity and residue preview inputs, without a launch command.
        data = json.dumps([*app.key, app.name, app.kind, app.location, app.family]).encode("ascii")
        with ExitStack() as stack:
            path, parent = self.cleaner.storage(stack, "PendingRestart", create=True)
            with windows.open_file(parent, path / f"{uuid4().hex}.json", create=True) as (file, _, _):
                file.write(data)
                file.flush()
                os.fsync(file.fileno())

    def pending_restarts(self):
        with ExitStack() as stack:
            try:
                path, parent = self.cleaner.storage(stack, "PendingRestart")
            except FileNotFoundError:
                return
            for name, attrs in windows.directory_entries(parent):
                if not RESTART_RECORD.fullmatch(name) or attrs & (windows.UNSAFE_ATTRIBUTES | windows.DIRECTORY):
                    continue
                try:
                    with windows.open_file(parent, path / name) as (file, _, stamp):
                        if stamp[3] > 512 * 1024:
                            continue
                        data = json.load(file)
                except (OSError, ValueError, RecursionError, windows.Unsafe):
                    continue
                if not isinstance(data, list) or len(data) != 6 or not all(isinstance(item, str) for item in data):
                    continue
                source, key, title, kind, location, family = data
                if source == "msix":
                    valid = kind == "MSIX" and FAMILY.fullmatch(family) and key == family.casefold()
                else:
                    valid = source in {"user", "machine32", "machine64"} and key and kind in {"Win32", "MSI"} and not family
                if valid:
                    yield name, installed.App((source, key), installed.label(title), "", "", kind,
                                              location=location, family=family)

    def complete_restart(self, name):
        if not RESTART_RECORD.fullmatch(name):
            raise windows.Unsafe("无效的重启复核记录")
        with ExitStack() as stack:
            try:
                path, parent = self.cleaner.storage(stack, "PendingRestart")
                with windows.open_file(parent, path / name, delete=True) as (_, handle, _):
                    windows.mark_delete(handle, path / name)
            except FileNotFoundError:
                pass

    def ai_preview(self, key):
        return self.package_preview(PRODUCTS[key])

    def package_preview(self, product):
        with ExitStack() as stack:
            data = self.cleaner.inventory(stack, product)
            rows = tuple(Residue(name, product.family, entry.stamp[3], True)
                         for name, entry in sorted(data.files.items()))
            root = self.cleaner.local / "Packages" / product.family
            return Preview(product.label, root, rows, product, data.signature(),
                           "仅列出此包的专属状态文件。共享目录和其他用户的数据已跳过。")

    def preview(self, app):
        if self.registration_present(app):
            raise PackageActive("仍有安装登记，或软件包已重新安装")
        if app.family:
            return self.package_preview(package_product(app.family))
        try:
            path = desktop_location(app.location, desktop_roots(self.cleaner.local))
        except (OSError, windows.Unsafe):
            return Preview(app.name, None, message="没有受支持的独立安装目录。共享或不明位置已跳过。")
        for other in installed.desktop_snapshot().apps:
            if other.key == app.key:
                continue
            try:
                claimed = local_path(other.location)
            except (OSError, windows.Unsafe):
                continue
            if path.is_relative_to(claimed) or claimed.is_relative_to(path):
                row = Residue(str(path), "多个桌面登记", None, False, "共享或重叠位置，已跳过")
                return Preview(app.name, path, (row,), message="此目录仍被其他安装登记引用。")
        reason = "只有桌面注册表线索，无法证明文件独占归属"
        try:
            size = desktop_size(path)
        except FileNotFoundError:
            return Preview(app.name, path, message="未发现登记的安装目录。")
        except (OSError, windows.Unsafe):
            size = None
        row = Residue(str(path), f"{app.name}（登记线索）", size, False, reason)
        return Preview(app.name, path, (row,), message="桌面应用的共享目录和归属不明数据已跳过。")

    def clean(self, preview, selected):
        require_standard_user()
        if preview.product is None or preview.signature is None:
            raise windows.Unsafe("所选项没有可靠归属")
        return self.cleaner.clean(preview.product, preview.signature, lambda _: None, selected=selected)

    def backups(self):
        with ExitStack() as stack:
            try:
                _, parent = self.cleaner.storage(stack, "Backups")
            except FileNotFoundError:
                return ()
            return tuple(sorted((name for name, attrs in windows.directory_entries(parent)
                                 if name.casefold().endswith(".zip")
                                 and not attrs & (windows.UNSAFE_ATTRIBUTES | windows.DIRECTORY)), reverse=True))

    def recover(self, name, restore):
        return self.cleaner.recover(name, restore=restore)
