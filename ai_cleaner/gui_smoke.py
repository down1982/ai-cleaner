"""Run packaged GUI interactions against temporary synthetic registrations and files."""

import time
import tkinter as tk
import traceback
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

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

    def showerror(self, _title, message, **_kwargs):
        self.errors.append(message)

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

    def wait():
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            root.update()
            if dialogs.errors:
                raise RuntimeError(dialogs.errors[-1])
            if not view.busy:
                return
            time.sleep(0.02)
        raise RuntimeError("界面操作超时")

    def select_app():
        key = next(item for item, app in view.visible_apps.items() if app == service.app)
        view.app_tree.selection_set(key)
        root.update()

    with (patch.object(installed, "start_appx", service.start),
          patch.object(uninstall, "require_standard_user"),
          patch.object(windows, "product_running", return_value=False)):
        view = Window(root, service, dialogs)
        wait()
        assert root.winfo_ismapped() and len(view.app_tree.get_children()) == 2
        view.sort("size")
        view.sort("size")
        assert next(iter(view.visible_apps.values())) == service.other
        view.search_entry.insert(0, "codex MSIX")
        root.update()
        assert len(view.app_tree.get_children()) == 1
        select_app()
        view.uninstall_button.invoke()
        wait()
        assert service.launches == 0 and service.marker.exists() and "取消" in view.status.get()

        dialogs.confirmed = True
        service.code = 1602
        view.uninstall_button.invoke()
        wait()
        assert service.launches == 1 and service.marker.exists() and "取消" in view.status.get()

        service.code = 42
        view.uninstall_button.invoke()
        wait()
        assert service.launches == 2 and service.marker.exists() and "42" in view.status.get()
        assert view.preview is None and first.is_file()

        service.code = 0
        view.uninstall_button.invoke()
        wait()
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
        wait()
        assert not first.exists() and second.is_file() and (ignored / "共享.txt").is_file()
        assert "已清理 1 个" in view.status.get()
        cleanup_backup = next(name for name in service.backups() if service.recover(name, False) == 1)

        view.tabs.select(view.backup_tab)
        wait()
        view.backup_tree.selection_set(cleanup_backup)
        root.update()
        view.verify_button.invoke()
        wait()
        assert "验证通过" in dialogs.messages[-1]
        view.restore_button.invoke()
        wait()
        restored = Path(dialogs.messages[-1].removeprefix("已导出到 "))
        assert (restored / "LocalState" / "会话.json").read_bytes() == b"session fixture"


def run(report):
    try:
        with TemporaryDirectory(prefix="ai-cleaner-gui-smoke-") as temporary:
            root = tk.Tk()
            try:
                exercise(root, Path(temporary))
            finally:
                root.destroy()
    except Exception:
        report.write_text(traceback.format_exc(), encoding="utf-8")
        return 1
    report.write_text("GUI synthetic smoke passed\n", encoding="utf-8")
    return 0
