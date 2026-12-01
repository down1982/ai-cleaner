"""Chinese Windows desktop interface for the uninstaller and archive manager."""

import ctypes
import queue
import sys
import threading
import tkinter as tk
from pathlib import Path
from tkinter import messagebox, ttk

from . import VERSION, windows
from .catalog import PRODUCTS
from .cleaner import PackageActive
from .uninstall import RESTART_MESSAGE, Uninstaller

BACKGROUND = "#edf2f0"
PAPER = "#ffffff"
TEXT = "#163330"
MUTED = "#415e5b"
ACCENT = "#00665c"


def readable_size(size):
    if size is None:
        return "未知"
    if size < 1024:
        return f"{size:,} B"
    for suffix in ("KiB", "MiB", "GiB"):
        size /= 1024
        if size < 1024 or suffix == "GiB":
            return f"{size:,.1f} {suffix}"


class Window:
    def __init__(self, root, service, dialogs=messagebox):
        self.root, self.service, self.dialogs = root, service, dialogs
        self.queue = queue.Queue()
        self.busy = False
        self.backup_refresh_pending = False
        self.apps = {}
        self.visible_apps = {}
        self.sort_column, self.descending = "name", False
        self.preview = None
        self.last_app = None
        self.last_state = None
        self.root.title(f"AI Cleaner {VERSION} · 应用卸载")
        self.root.geometry("1070x690")
        self.root.minsize(850, 560)
        self.root.configure(background=BACKGROUND)
        self.root.protocol("WM_DELETE_WINDOW", self.close)
        self.style()
        self.status = tk.StringVar(value="正在读取 Windows 安装登记…")
        self.search = tk.StringVar()
        self.search.trace_add("write", lambda *_: self.render_apps())
        self.detail = tk.StringVar(value="选择应用可查看安装信息。")
        self.residue_note = tk.StringVar(value="卸载后可在此查看残留。也可单独扫描已卸载的 AI 应用。")
        self.residue_path = tk.StringVar()
        self.build()
        self.refresh()

    def style(self):
        style = ttk.Style(self.root)
        style.theme_use("clam")
        font = ("Microsoft YaHei UI", 10)
        style.configure(".", background=BACKGROUND, foreground=TEXT, font=font)
        style.configure("TButton", background=PAPER, padding=(12, 7), borderwidth=1)
        style.map("TButton", background=[("active", "#dcebe6")])
        style.configure("Accent.TButton", background=ACCENT, foreground=PAPER, bordercolor=ACCENT)
        style.map("Accent.TButton", background=[("disabled", "#d8e1df"), ("active", "#004f47")],
                  foreground=[("disabled", "#5c7270")])
        style.configure("Title.TLabel", font=("Microsoft YaHei UI", 24, "bold"))
        style.configure("Muted.TLabel", foreground=MUTED)
        style.configure("Treeview", background=PAPER, fieldbackground=PAPER, rowheight=34, borderwidth=0)
        style.map("Treeview", background=[("selected", "#cce9e1")], foreground=[("selected", TEXT)])
        style.configure("Treeview.Heading", background="#dfeae7", padding=(8, 8), font=(*font, "bold"))
        style.configure("TNotebook", borderwidth=0, tabmargins=(0, 0, 0, 3))
        style.configure("TNotebook.Tab", padding=(18, 8), background="#dfeae7")
        style.map("TNotebook.Tab", background=[("selected", PAPER)], foreground=[("selected", ACCENT)])
        style.configure("TEntry", fieldbackground=PAPER, padding=6)

    def build(self):
        header = ttk.Frame(self.root, padding=(22, 15, 22, 12))
        header.pack(fill="x")
        ttk.Label(header, text="AI Cleaner", style="Title.TLabel").pack(side="left")
        ttk.Label(header, text="Windows 便携卸载工具", style="Muted.TLabel").pack(side="left", padx=15, pady=(12, 0))
        self.activity = ttk.Progressbar(header, mode="indeterminate", length=100)
        self.activity.pack(side="right", pady=(12, 0))
        self.tabs = ttk.Notebook(self.root)
        self.tabs.pack(fill="both", expand=True, padx=22)
        self.app_tab = ttk.Frame(self.tabs, padding=(12, 10))
        self.residue_tab = ttk.Frame(self.tabs, padding=(12, 10))
        self.backup_tab = ttk.Frame(self.tabs, padding=(12, 10))
        self.tabs.add(self.app_tab, text="已安装应用")
        self.tabs.add(self.residue_tab, text="卸载残留")
        self.tabs.add(self.backup_tab, text="备份与恢复")
        self.build_apps()
        self.build_residue()
        self.build_backups()
        ttk.Label(self.root, textvariable=self.status, wraplength=795, style="Muted.TLabel",
                  padding=(24, 7, 20, 9)).pack(fill="x")
        self.tabs.bind("<<NotebookTabChanged>>", self.tab_changed)
        self.root.bind("<F5>", lambda _: self.refresh_current())
        self.root.bind("<Control-f>", lambda _: self.focus_search())

    @staticmethod
    def table(parent, columns, selection="browse"):
        frame = ttk.Frame(parent)
        frame.pack(fill="both", expand=True)
        tree = ttk.Treeview(frame, show="headings", columns=[key for key, *_ in columns], selectmode=selection)
        for key, title, width, stretch in columns:
            tree.heading(key, text=title)
            tree.column(key, width=width, minwidth=60, stretch=stretch,
                        anchor="e" if key == "size" else "w")
        scrollbar = ttk.Scrollbar(frame, orient="vertical", command=tree.yview)
        tree.configure(yscrollcommand=scrollbar.set)
        scrollbar.pack(side="right", fill="y")
        tree.pack(side="left", fill="both", expand=True)
        return tree

    def build_apps(self):
        bar = ttk.Frame(self.app_tab)
        bar.pack(fill="x", pady=(0, 9))
        ttk.Label(bar, text="搜索").pack(side="left")
        self.search_entry = ttk.Entry(bar, textvariable=self.search, width=38)
        self.search_entry.pack(side="left", padx=8)
        self.count = ttk.Label(bar, style="Muted.TLabel")
        self.count.pack(side="left", padx=5)
        self.refresh_button = ttk.Button(bar, text="刷新", command=self.refresh)
        self.refresh_button.pack(side="right")
        self.app_columns = (
            ("name", "应用名称", 280, True), ("publisher", "发布者", 190, True),
            ("version", "版本", 105, False), ("kind", "类型", 69, False),
            ("scope", "范围", 83, False), ("size", "登记大小", 95, False),
        )
        self.app_tree = self.table(self.app_tab, self.app_columns)
        self.app_tree.bind("<<TreeviewSelect>>", lambda _: self.app_selection())
        self.app_tree.bind("<Return>", lambda _: self.request_uninstall())
        row = ttk.Frame(self.app_tab)
        row.pack(fill="x", pady=(9, 0))
        ttk.Label(row, textvariable=self.detail, wraplength=625).pack(side="left", fill="x", expand=True)
        self.uninstall_button = ttk.Button(row, text="卸载所选应用", style="Accent.TButton",
                                           command=self.request_uninstall)
        self.uninstall_button.pack(side="right")
        self.windows_button = ttk.Button(row, text="Windows 卸载列表", command=self.open_windows)
        self.windows_button.pack(side="right", padx=8)
        self.app_selection()

    def build_residue(self):
        bar = ttk.Frame(self.residue_tab)
        bar.pack(fill="x")
        self.ai_choices = ttk.Combobox(bar, state="readonly", width=26,
                                       values=[product.label for product in PRODUCTS.values()])
        self.ai_choices.current(0)
        self.ai_choices.pack(side="left", padx=(0, 8))
        self.ai_scan_button = ttk.Button(bar, text="扫描 AI 应用残留", command=self.scan_ai)
        self.ai_scan_button.pack(side="left")
        self.rescan_button = ttk.Button(bar, text="重扫当前残留", command=self.rescan)
        self.rescan_button.pack(side="right")
        ttk.Label(self.residue_tab, textvariable=self.residue_note, wraplength=780).pack(
            fill="x", pady=(8, 2))
        ttk.Label(self.residue_tab, textvariable=self.residue_path, wraplength=780, style="Muted.TLabel").pack(
            fill="x", pady=(0, 8))
        self.residue_tree = self.table(self.residue_tab, (
            ("name", "文件或目录", 335, True), ("owner", "归属", 220, False),
            ("size", "大小", 88, False), ("reason", "处理方式", 210, True),
        ), "extended")
        self.residue_tree.tag_configure("skip", foreground=MUTED)
        self.residue_tree.bind("<<TreeviewSelect>>", lambda _: self.residue_selection())
        row = ttk.Frame(self.residue_tab)
        row.pack(fill="x", pady=(8, 0))
        self.select_button = ttk.Button(row, text="选择全部可清理项", command=self.select_residue)
        self.select_button.pack(side="left")
        self.clean_button = ttk.Button(row, text="备份并清理所选", style="Accent.TButton", command=self.request_clean)
        self.clean_button.pack(side="right")
        self.scan_again = None
        self.residue_selection()

    def build_backups(self):
        bar = ttk.Frame(self.backup_tab)
        bar.pack(fill="x", pady=(0, 9))
        ttk.Label(bar, text="已校验的 ZIP 可导出到新的独立目录。", style="Muted.TLabel").pack(side="left")
        self.backup_refresh_button = ttk.Button(bar, text="刷新备份", command=self.load_backups)
        self.backup_refresh_button.pack(side="right")
        self.backup_tree = self.table(self.backup_tab, (("file", "本地备份文件", 695, True),))
        self.backup_tree.bind("<<TreeviewSelect>>", lambda _: self.backup_selection())
        row = ttk.Frame(self.backup_tab)
        row.pack(fill="x", pady=(8, 0))
        self.restore_button = ttk.Button(row, text="验证并导出", style="Accent.TButton",
                                         command=lambda: self.recover(True))
        self.restore_button.pack(side="right")
        self.verify_button = ttk.Button(row, text="验证 ZIP", command=lambda: self.recover(False))
        self.verify_button.pack(side="right", padx=8)
        self.backup_selection()

    def button(self, widget, enabled):
        widget.state(["!disabled"] if enabled and not self.busy else ["disabled"])

    def app_selection(self):
        app = self.selected_app()
        self.button(self.uninstall_button, app is not None and not app.protected)
        self.button(self.windows_button, app is not None and not app.family)
        if app is None:
            value = "选择应用可查看安装信息。"
        elif app.protected:
            value = f"{app.name} · Windows 标记为受保护或不支持卸载"
        else:
            value = f"{app.name} · {app.kind} · {app.scope}"
        self.detail.set(value)

    def selected_app(self):
        selection = self.app_tree.selection()
        return self.visible_apps.get(selection[0]) if selection else None

    def residue_selection(self):
        self.button(self.rescan_button, self.scan_again is not None)
        self.button(self.select_button, self.preview is not None and any(row.selectable for row in self.preview.rows))
        self.button(self.clean_button, bool(self.selected_residue()))

    def backup_selection(self):
        enabled = bool(self.backup_tree.selection())
        self.button(self.verify_button, enabled)
        self.button(self.restore_button, enabled)

    def set_busy(self, value):
        self.busy = value
        if value:
            self.activity.start(14)
        else:
            self.activity.stop()
        for widget in (self.refresh_button, self.ai_scan_button, self.backup_refresh_button):
            self.button(widget, True)
        self.app_selection()
        self.residue_selection()
        self.backup_selection()

    def work(self, message, operation, done, *, on_failure=None):
        if self.busy:
            return
        self.set_busy(True)
        if message:
            self.status.set(message)

        def run():
            try:
                self.queue.put((True, operation()))
            except Exception as error:
                self.queue.put((False, error))

        threading.Thread(target=run, daemon=True).start()
        self.root.after(35, self.finish, done, on_failure)

    def finish(self, done, on_failure):
        try:
            success, value = self.queue.get_nowait()
        except queue.Empty:
            self.root.after(35, self.finish, done, on_failure)
            return
        self.set_busy(False)
        if success:
            done(value)
        else:
            message = str(value)
            blocked = isinstance(value, PackageActive)
            if isinstance(value, OSError) and getattr(value, "winerror", None) in {32, 33}:
                blocked = True
                message = f"文件或目录正在使用。请关闭占用它的程序后重试。{message}"
            if on_failure:
                on_failure(message)
            if blocked:
                self.status.set(f"暂不可操作。{message}")
            else:
                self.status.set("操作未完成。")
                self.dialogs.showerror("操作未完成", message, parent=self.root)
        if not self.busy and self.backup_refresh_pending:
            self.backup_refresh_pending = False
            if self.tabs.select() == str(self.backup_tab):
                self.load_backups(preserve_status=True)

    def close(self):
        if self.busy:
            self.dialogs.showinfo("操作进行中", "请等待当前操作结束后关闭窗口。", parent=self.root)
        else:
            self.root.destroy()

    def focus_search(self):
        self.tabs.select(self.app_tab)
        self.search_entry.focus_set()

    def tab_changed(self, _):
        if self.tabs.select() == str(self.backup_tab):
            self.load_backups()
        else:
            self.backup_refresh_pending = False

    def refresh_current(self):
        page = self.tabs.select()
        if page == str(self.backup_tab):
            self.load_backups()
        elif page == str(self.residue_tab):
            self.rescan()
        else:
            self.refresh()

    def refresh(self, prefix=""):
        last_app, state = self.last_app, self.last_state

        def read():
            snapshot = self.service.snapshot()
            notices = list(snapshot.issues)
            candidates, records = {}, {}
            if last_app and state in {"pending", "external", "restart"}:
                candidates[last_app.key] = last_app
            try:
                for name, app in self.service.pending_restarts():
                    candidates.setdefault(app.key, app)
                    records.setdefault(app.key, []).append(name)
            except (OSError, windows.Unsafe) as error:
                notices.append(f"暂时无法读取重启后的复核记录。{error}")
            needs_restart = False
            for key, app in candidates.items():
                try:
                    if not self.service.registration_present(app):
                        return snapshot, (app, records.get(key, ())), notices
                except (OSError, windows.Unsafe) as error:
                    notices.append(f"暂时无法复核 {app.name} 的卸载状态。{error}")
                needs_restart = needs_restart or key in records or (app is last_app and state == "restart")
            if needs_restart and not prefix.startswith(RESTART_MESSAGE):
                notices.append(RESTART_MESSAGE)
            return snapshot, None, notices

        def show(data):
            snapshot, removed, notices = data
            self.apps = {app.key: app for app in snapshot.apps if not app.hidden}
            self.render_apps()
            self.status.set("  ".join(part for part in (prefix, *notices, f"已读取 {len(self.apps)} 个应用。") if part))
            if removed:
                app, records = removed
                message = prefix or "已复核卸载登记。"
                if prefix.startswith(RESTART_MESSAGE):
                    message += " 已复核卸载登记。"
                self.scan_app(app, message, records)

        self.work("正在读取 Windows 安装登记…", read, show)

    def sort(self, column):
        self.descending = not self.descending if self.sort_column == column else False
        self.sort_column = column
        self.render_apps()

    def render_apps(self):
        previous = self.selected_app()
        terms = self.search.get().casefold().split()
        apps = [app for app in self.apps.values()
                if all(term in " ".join((app.name, app.publisher, app.kind, app.version, app.scope)).casefold()
                       for term in terms)]
        apps.sort(key=lambda app: (app.name.casefold(), app.key))
        column = self.sort_column
        if column == "size":
            apps = sorted((app for app in apps if app.size is not None),
                          key=lambda app: app.size, reverse=self.descending) + [app for app in apps if app.size is None]
        else:
            apps.sort(key=lambda app: getattr(app, column).casefold(), reverse=self.descending)
        for key, title, *_ in self.app_columns:
            arrow = (" ▼" if self.descending else " ▲") if key == column else ""
            self.app_tree.heading(key, text=title + arrow, command=lambda key=key: self.sort(key))
        self.app_tree.delete(*self.app_tree.get_children())
        self.visible_apps.clear()
        for index, app in enumerate(apps):
            item = self.app_tree.insert("", "end", iid=str(index), values=(
                app.name, app.publisher or "—", app.version or "—", app.kind, app.scope, readable_size(app.size),
            ))
            self.visible_apps[item] = app
            if previous and previous.key == app.key:
                self.app_tree.selection_set(item)
        self.count.configure(text=f"{len(apps)} / {len(self.apps)}")
        self.app_selection()

    def request_uninstall(self):
        app = self.selected_app()
        if self.busy or app is None or app.protected:
            return
        self.work("正在核对所选卸载入口…", lambda: self.service.prepare(app), self.confirm_uninstall)

    def confirm_uninstall(self, plan):
        app = plan.app
        intro = f"{app.name} · {app.kind} · {app.scope}\n\n"
        if plan.kind == "settings":
            title = "打开 Windows 卸载列表"
            body = f"{plan.reason}\n\n确认打开 Windows 的卸载列表后，请在列表中选择所需应用。"
        else:
            title = "确认卸载"
            body = f"将使用以下卸载入口。\n{plan.target}"
            if plan.kind == "vendor":
                body += f"\n签名发布者：{app.publisher}"
            if app.family and any(app.family.casefold() == product.family.casefold() for product in PRODUCTS.values()):
                body += "\n\n应用退出后，AI Cleaner 会先归档并验证专属会话与配置。"
        if not self.dialogs.askyesno(title, intro + body, parent=self.root, default="no"):
            self.status.set("已取消。")
            return
        self.last_app, self.last_state = app, None
        self.scan_again = None
        self.show_preview(None)
        self.work("正在等待 Windows 或厂商卸载程序…", lambda: self.service.uninstall(plan), self.uninstall_done)

    def open_windows(self):
        app = self.selected_app()
        if self.busy or app is None or app.family:
            return
        self.last_app, self.last_state = app, None
        self.scan_again = None
        self.show_preview(None)
        self.work("正在打开 Windows 卸载列表…", self.service.open_desktop_settings, self.uninstall_done)

    def uninstall_done(self, result):
        self.last_state = result.state
        message = result.message
        if result.backup:
            message += f" 已校验备份 {result.backup.name}。"
        if result.state == "removed":
            self.last_state = "pending"
        self.refresh(message)

    def scan_app(self, app, prefix="", restart_records=()):
        def read():
            preview = self.service.preview(app)
            notices = []
            for name in restart_records:
                try:
                    self.service.complete_restart(name)
                except (OSError, windows.Unsafe) as error:
                    notices.append(f"无法清除已复核的重启记录。{error}")
            return preview, notices

        def show(data):
            preview, notices = data
            if self.last_app and self.last_app.key == app.key:
                self.last_state = "removed"
            self.scan_again = lambda: self.scan_app(app)
            self.show_preview(preview, "  ".join(part for part in (prefix, *notices) if part))

        self.scan_again = lambda: self.scan_app(app, prefix, restart_records)
        self.show_preview(None)
        self.tabs.select(self.residue_tab)
        self.work("正在复核卸载状态并扫描残留…", read, show, on_failure=self.residue_note.set)

    def scan_ai(self):
        key = tuple(PRODUCTS)[self.ai_choices.current()]
        self.scan_again = self.scan_ai
        self.show_preview(None)
        self.work("正在扫描所选 AI 应用的专属残留…", lambda: self.service.ai_preview(key), self.show_preview,
                  on_failure=self.residue_note.set)

    def rescan(self):
        if self.scan_again and not self.busy:
            self.scan_again()

    def show_preview(self, preview, prefix=""):
        self.preview = preview
        self.residue_tree.delete(*self.residue_tree.get_children())
        self.residue_note.set(preview.message if preview else "等待残留扫描。")
        self.residue_path.set(str(preview.root) if preview and preview.root else "")
        if preview:
            for index, row in enumerate(preview.rows):
                self.residue_tree.insert("", "end", iid=str(index), values=(
                    row.name, row.owner, readable_size(row.size), row.reason or "可清理"),
                    tags=() if row.selectable else ("skip",))
            total = sum(row.size for row in preview.rows if row.selectable)
            note = f"{preview.title} · {len(preview.rows)} 项，{readable_size(total)} 可清理。"
            self.status.set(f"{prefix}  {note}".strip())
        self.residue_selection()

    def selected_residue(self):
        if self.preview is None:
            return ()
        return tuple(self.preview.rows[int(item)].name for item in self.residue_tree.selection()
                     if self.preview.rows[int(item)].selectable)

    def select_residue(self):
        if self.preview:
            self.residue_tree.selection_set([str(index) for index, row in enumerate(self.preview.rows) if row.selectable])

    def request_clean(self):
        selected, preview = self.selected_residue(), self.preview
        if self.busy or not selected:
            return
        if not self.dialogs.askyesno("确认清理", f"验证备份后删除选中的 {len(selected)} 个文件？",
                                     parent=self.root, default="no"):
            self.status.set("已取消清理。")
            return

        def done(result):
            path, count = result
            self.show_preview(None)
            self.status.set(f"已清理 {count} 个文件。已校验备份 {path.name}。可重扫当前残留。")

        self.work("正在备份、验证并清理…", lambda: self.service.clean(preview, selected), done)

    def load_backups(self, *, preserve_status=False):
        if self.busy:
            self.backup_refresh_pending = True
            return

        def show(names):
            self.backup_tree.delete(*self.backup_tree.get_children())
            for name in names:
                self.backup_tree.insert("", "end", iid=name, values=(name,))
            self.backup_selection()
            if not preserve_status:
                self.status.set(f"发现 {len(names)} 个本地 ZIP。")

        self.work("" if preserve_status else "正在读取备份目录…", self.service.backups, show)

    def recover(self, restore):
        selection = self.backup_tree.selection()
        if not selection or self.busy:
            return
        name = selection[0]
        if restore and not self.dialogs.askyesno("确认导出", f"验证并将 {name} 导出到新的独立目录？",
                                                 parent=self.root, default="no"):
            return

        def done(result):
            message = f"已导出到 {result}" if restore else f"备份验证通过，共 {result} 个文件。"
            self.status.set(message)
            self.dialogs.showinfo("已导出" if restore else "验证通过", message, parent=self.root)

        self.work("正在验证 ZIP…", lambda: self.service.recover(name, restore), done)


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "--self-test":
        from .gui_smoke import run

        return run(Path(sys.argv[2]))
    try:
        root = tk.Tk()
        Window(root, Uninstaller())
        root.mainloop()
    except (OSError, tk.TclError, windows.Unsafe) as error:
        ctypes.windll.user32.MessageBoxW(None, str(error), "无法启动 AI Cleaner", 0x10)
        return 1
    return 0
