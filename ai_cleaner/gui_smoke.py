"""Run packaged GUI interactions against temporary synthetic registrations and files."""

import time
import tkinter as tk
import traceback
from ctypes import set_last_error
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Event
from unittest.mock import MagicMock, patch

from . import installed, uninstall, windows
from .catalog import PRODUCTS
from .gui import Window
from .uninstall import Plan, Uninstaller


class Dialogs:
    confirmed = False

    def __init__(self):
        self.errors = []
        self.messages = []

    def askyesno(self, *_args, **_kwargs):
        return self.confirmed

    def showerror(self, title, message, **_kwargs):
        self.errors.append((title, message))

    def showinfo(self, _title, message, **_kwargs):
        self.messages.append(message)


class FixtureProcess:
    def __init__(self, code, marker):
        self.returncode, self.marker = code, marker

    def __enter__(self):
        return self

    def __exit__(self, *_args):
        pass

    def communicate(self):
        if self.returncode == 0:
            self.marker.unlink()


class Fixture(Uninstaller):
    def __init__(self, local):
        super().__init__(local)
        self.product = PRODUCTS["codex"]
        self.marker = local / "registered"
        self.marker.touch()
        self.code = 0
        self.launches = 0
        self.app = installed.App(
            ("msix", self.product.family.casefold()), self.product.label, "合成发布者", "1.0.0.0", "MSIX",
            200, family=self.product.family, full_name="OpenAI.Codex_1.0.0.0_x64__2p2nqsd0c76g0",
        )
        self.other = installed.App(("user", "fixture"), "合成桌面应用", "合成发布者", "2", "Win32", 400)
        self.cleaner.status = lambda _: "合成应用仍在安装列表" if self.marker.exists() else None

    def snapshot(self):
        apps = (self.other, self.app) if self.marker.exists() else (self.other,)
        return installed.Snapshot(apps)

    def prepare(self, app):
        assert app == self.app and self.marker.exists()
        return Plan(app, "msix", app.full_name)

    def registration_present(self, app):
        return app == self.app and self.marker.exists()

    def start(self, script, package):
        assert script == installed.APPX_REMOVE and package == self.app.full_name
        self.launches += 1
        return FixtureProcess(self.code, self.marker)


def wait(root, view, dialogs=None):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        root.update()
        if dialogs is not None and dialogs.errors:
            raise RuntimeError(dialogs.errors[-1][1])
        if not view.busy:
            return
        time.sleep(0.02)
    raise RuntimeError("界面操作超时")


def exercise(root, local):
    service, dialogs = Fixture(local), Dialogs()
    files = local / "Packages" / service.product.family / "LocalState"
    files.mkdir(parents=True)
    first, second = files / "会话.json", files / "配置.json"
    first.write_bytes(b"session fixture")
    second.write_bytes(b"configuration fixture")
    ignored = files.parent / "TempState"
    ignored.mkdir()
    (ignored / "共享.txt").touch()

    def select_app():
        key = next(item for item, app in view.visible_apps.items() if app == service.app)
        view.app_tree.selection_set(key)
        root.update()

    with (patch.object(installed, "start_appx", service.start),
          patch.object(uninstall, "require_standard_user"),
          patch.object(windows, "product_running", return_value=False)):
        view = Window(root, service, dialogs)
        wait(root, view, dialogs)
        assert root.winfo_ismapped() and len(view.app_tree.get_children()) == 2
        view.sort("size")
        view.sort("size")
        assert next(iter(view.visible_apps.values())) == service.other
        view.search_entry.insert(0, "codex MSIX")
        root.update()
        assert len(view.app_tree.get_children()) == 1
        select_app()
        view.uninstall_button.invoke()
        wait(root, view, dialogs)
        assert service.launches == 0 and service.marker.exists() and "取消" in view.status.get()

        dialogs.confirmed = True
        service.code = 1602
        view.uninstall_button.invoke()
        wait(root, view, dialogs)
        assert service.launches == 1 and service.marker.exists() and "取消" in view.status.get()

        service.code = 42
        view.uninstall_button.invoke()
        wait(root, view, dialogs)
        assert service.launches == 2 and service.marker.exists() and "42" in view.status.get()
        assert view.preview is None and first.is_file()

        service.code = 0
        view.uninstall_button.invoke()
        wait(root, view, dialogs)
        assert service.launches == 3 and not service.marker.exists()
        assert not view.app_tree.get_children() and len(view.preview.rows) == 2
        assert view.tabs.select() == str(view.residue_tab) and len(service.backups()) == 3
        item = next(item for item in view.residue_tree.get_children()
                    if "会话.json" in view.residue_tree.item(item, "values")[0])
        view.residue_tree.selection_set(item)
        root.update()
        dialogs.confirmed = False
        view.clean_button.invoke()
        assert first.is_file() and "取消" in view.status.get()
        dialogs.confirmed = True
        view.clean_button.invoke()
        wait(root, view, dialogs)
        assert not first.exists() and second.is_file() and (ignored / "共享.txt").is_file()
        assert "已清理 1 个" in view.status.get()
        cleanup_backup = next(name for name in service.backups() if service.recover(name, False) == 1)

        # Switch tabs while a snapshot is still in flight. Backups should load without another click.
        gate = Event()
        snapshot = service.snapshot

        def delayed_snapshot():
            if not gate.wait(10):
                raise RuntimeError("合成清单等待超时")
            return snapshot()

        view.tabs.select(view.app_tab)
        root.update()
        with patch.object(service, "snapshot", side_effect=delayed_snapshot):
            view.refresh_button.invoke()
            try:
                view.tabs.select(view.backup_tab)
                root.update()
                assert view.busy and not view.backup_tree.get_children()
            finally:
                gate.set()
            wait(root, view, dialogs)
        assert cleanup_backup in view.backup_tree.get_children()
        assert "已读取" in view.status.get()
        view.backup_tree.selection_set(cleanup_backup)
        root.update()
        view.verify_button.invoke()
        wait(root, view, dialogs)
        assert "验证通过" in dialogs.messages[-1]
        view.restore_button.invoke()
        wait(root, view, dialogs)
        restored = Path(dialogs.messages[-1].removeprefix("已导出到 "))
        assert (restored / "LocalState" / "会话.json").read_bytes() == b"session fixture"


def exercise_restart(root, local):
    local = local.resolve(strict=True)
    folder = local / "合成桌面应用"
    folder.mkdir()
    leftover = folder / "残留.txt"
    leftover.write_bytes(b"desktop fixture")
    code = "{43C1A2B3-4242-4444-9999-1234567890AB}"
    app = installed.App(("machine64", code.casefold()), folder.name, "合成发布者", "1", "MSI",
                        location=str(folder))
    child = MagicMock(returncode=3010)
    service, dialogs = Uninstaller(local), Dialogs()
    dialogs.confirmed = True
    with (patch.object(uninstall, "require_standard_user"),
          patch.object(uninstall, "desktop_roots", return_value=(local,)),
          patch.object(uninstall, "msi_contexts", return_value=[4]) as contexts,
          patch.object(uninstall, "msi_property", return_value=app.name),
          patch.object(installed, "desktop_snapshot", return_value=installed.Snapshot((app,))) as snapshot,
          patch.object(installed, "appx_snapshot", return_value=()),
          patch.object(installed, "start_process", return_value=child) as start):
        root.withdraw()
        window = tk.Toplevel(root)
        view = Window(window, service, dialogs)
        wait(root, view, dialogs)
        view.app_tree.selection_set(view.app_tree.get_children()[0])
        root.update()
        view.uninstall_button.invoke()
        wait(root, view, dialogs)
        start.assert_called_once_with(installed.system_path() / "msiexec.exe", ["/x", code, "/norestart"],
                                      cwd=installed.system_path())
        child.communicate.assert_called_once_with()
        assert "需要重启" in view.status.get() and view.preview is None
        assert len(tuple(service.pending_restarts())) == 1
        window.destroy()

        # The visible desktop entry can disappear before Windows Installer drops its product registration.
        snapshot.return_value = installed.Snapshot(())
        window = tk.Toplevel(root)
        service = Uninstaller(local)
        view = Window(window, service, dialogs)
        wait(root, view, dialogs)
        assert not view.app_tree.get_children() and view.preview is None
        assert "需要重启" in view.status.get() and not view.scan_again

        contexts.return_value = []
        view.refresh_button.invoke()
        wait(root, view, dialogs)
        assert "已复核卸载登记" in view.status.get() and view.tabs.select() == str(view.residue_tab)
        assert view.preview.root == folder and len(view.preview.rows) == 1
        assert not view.preview.rows[0].selectable and not tuple(service.pending_restarts())
        assert leftover.read_bytes() == b"desktop fixture"
        window.destroy()


def exercise_scan_protection(root, local):
    product = PRODUCTS["codex"]
    folder = local / "Packages" / product.family / "LocalState"
    folder.mkdir(parents=True)
    leftover = folder / "会话.json"
    leftover.write_bytes(b"process fixture")
    service, dialogs = Uninstaller(local), Dialogs()
    dialogs.confirmed = True
    app = installed.App(("msix", product.family.casefold()), product.label, "", "", "MSIX", family=product.family)

    def snapshot_failure(*_):
        set_last_error(5)  # ERROR_ACCESS_DENIED
        return windows.INVALID_HANDLE

    with (patch.object(installed, "desktop_snapshot", return_value=installed.Snapshot(())),
          patch.object(installed, "appx_snapshot", side_effect=windows.Unsafe("读取 MSIX 注册超时")),
          patch.object(windows, "product_running", side_effect=AssertionError("unexpected process query")) as running):
        view = Window(root, service, dialogs)
        wait(root, view, dialogs)
        view.refresh_button.invoke()
        wait(root, view, dialogs)
        assert "MSIX 列表不可用" in view.status.get()
        running.assert_not_called()

    with (patch.object(windows, "package_registered", return_value=False) as registered,
          patch.object(uninstall, "require_standard_user")):
        view.tabs.select(view.residue_tab)
        root.update()
        with patch.object(windows, "product_running", return_value=True):
            view.ai_scan_button.invoke()
            wait(root, view, dialogs)
            assert "同名进程仍在运行" in view.residue_note.get()
            view.scan_app(app)
            wait(root, view, dialogs)
            assert "同名进程仍在运行" in view.status.get()
            assert view.preview is None and view.clean_button.instate(["disabled"])

        with patch.object(windows, "process_snapshot", side_effect=snapshot_failure):
            view.ai_scan_button.invoke()
            wait(root, view)
            title, text = dialogs.errors.pop()
            assert title == "操作未完成" and "无法核对 Windows 进程状态" in text and "WinError 5" in text
            assert view.residue_note.get() == text
            assert view.preview is None and view.clean_button.instate(["disabled"])

        with (patch.object(windows, "product_running", return_value=False),
              leftover.open("ab")):
            view.ai_scan_button.invoke()
            wait(root, view, dialogs)
            assert "文件或目录正在使用" in view.residue_note.get() and "WinError 32" in view.residue_note.get()
            assert view.preview is None and view.clean_button.instate(["disabled"])

        registered.return_value = True
        with patch.object(windows, "product_running") as running:
            view.ai_scan_button.invoke()
            wait(root, view, dialogs)
            assert "当前用户仍注册了此软件包" in view.residue_note.get()
            running.assert_not_called()

        registered.return_value = False
        with patch.object(windows, "product_running", return_value=False) as running:
            view.rescan_button.invoke()
            wait(root, view, dialogs)
            assert len(view.preview.rows) == 1
            view.select_button.invoke()
            root.update()
            assert view.clean_button.instate(["!disabled"])
            running.return_value = True
            view.clean_button.invoke()
            wait(root, view, dialogs)
            assert "同名进程仍在运行" in view.status.get()
            assert leftover.read_bytes() == b"process fixture"
            assert not service.backups()


def run(report):
    try:
        for scenario in (exercise, exercise_restart, exercise_scan_protection):
            with TemporaryDirectory(prefix="ai-cleaner-gui-smoke-") as temporary:
                root = tk.Tk()
                try:
                    scenario(root, Path(temporary))
                finally:
                    root.destroy()
    except Exception:
        report.write_text(traceback.format_exc(), encoding="utf-8")
        return 1
    report.write_text("GUI synthetic smoke passed\n", encoding="utf-8")
    return 0
