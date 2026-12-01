import zipfile
from contextlib import ExitStack
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from uuid import uuid4

from . import archive, windows
from .catalog import STATE_DIRECTORIES, blocked_reason


@dataclass
class Source:
    path: Path
    file: object
    handle: int
    stamp: tuple


@dataclass
class Inventory:
    files: dict[str, Source] = field(default_factory=dict)
    directories: dict = field(default_factory=dict)
    total: int = 0

    def signature(self):
        return (
            {name: row.stamp for name, row in self.files.items()},
            {name: (identity, entries) for name, (_, _, identity, entries) in self.directories.items()},
        )

    def check_unchanged(self):
        for path, handle, _, expected in self.directories.values():
            windows.metadata(handle, path, directory=True)
            if tuple(sorted(windows.directory_entries(handle))) != expected:
                raise windows.Unsafe(f"备份期间目录内容发生变化 {path}")
        for source in self.files.values():
            self.check_file(source)

    @staticmethod
    def check_file(source):
        if windows.file_stamp(source.handle, source.path, for_delete=True) != source.stamp:
            raise windows.Unsafe(f"备份期间文件发生变化 {source.path}")
        windows.check_streams(source.handle, source.path)


def collect(stack, parent, path, relative, inventory, for_delete):
    if len(inventory.directories) >= archive.MAX_DIRECTORIES or len(relative) >= archive.MAX_DEPTH:
        raise windows.Unsafe("目录数量或深度超过限制")
    handle, identity = stack.enter_context(windows.pin_directory(parent, path))
    entries = tuple(sorted(windows.directory_entries(handle)))
    if len({name.casefold() for name, _ in entries}) != len(entries):
        raise windows.Unsafe(f"目录包含仅大小写不同的条目 {path}")
    inventory.directories["/".join(relative)] = (path, handle, identity, entries)
    for name, attrs in entries:
        child = path / name
        parts = (*relative, name)
        if attrs & windows.UNSAFE_ATTRIBUTES:
            raise windows.Unsafe(f"检测到重解析点、离线或加密数据 {child}")
        if attrs & windows.DIRECTORY:
            collect(stack, handle, child, parts, inventory, for_delete)
            continue
        if len(inventory.files) >= archive.MAX_FILES:
            raise windows.Unsafe("文件数量超过限制")
        file, file_handle, stamp = stack.enter_context(
            windows.open_file(handle, child, delete=for_delete, source=True)
        )
        inventory.total += stamp[3]
        if inventory.total > archive.MAX_BYTES:
            raise windows.Unsafe("文件总大小超过 2 GiB")
        inventory.files["/".join(parts)] = Source(child, file, file_handle, stamp)


class PackageActive(windows.Unsafe):
    """The application is installed or a matching process is running."""


class Cleaner:
    def __init__(self, local, status=blocked_reason):
        self.local = local
        self.status = status

    def require_inactive(self, product):
        reason = self.status(product)
        if reason:
            raise PackageActive(reason)

    def inventory(self, stack, product, for_delete=False, *, for_backup=False):
        if for_backup:
            if windows.product_running(product.family, product.executables):
                raise PackageActive("请完全退出此应用后再备份")
        else:
            self.require_inactive(product)
        parent = windows.pin_path(stack, self.local)
        packages = self.local / "Packages"
        root = packages / product.family
        try:
            parent, _ = stack.enter_context(windows.pin_directory(parent, packages))
        except FileNotFoundError:
            return Inventory()
        matched = [
            name for name, _ in windows.directory_entries(parent)
            if name.casefold() == product.family.casefold()
        ]
        if not matched:
            return Inventory()
        if len(matched) != 1:
            raise windows.Unsafe(f"存在多个大小写冲突的软件包目录 {root}")
        root = packages / matched[0]
        handle, identity = stack.enter_context(windows.pin_directory(parent, root))
        entries = tuple(sorted(windows.directory_entries(handle)))
        inventory = Inventory(directories={"": (root, handle, identity, entries)})
        seen = set()
        for actual, _ in entries:
            for section in STATE_DIRECTORIES:
                if actual.casefold() == section.casefold():
                    if section in seen:
                        raise windows.Unsafe(f"软件包包含大小写冲突的目录 {root / actual}")
                    seen.add(section)
                    collect(stack, handle, root / actual, (section,), inventory, for_delete)
        inventory.check_unchanged()
        return inventory

    def storage(self, stack, section, create=False):
        handle = windows.pin_path(stack, self.local)
        path = self.local / "AI Cleaner"
        disposition = 3 if create else 1  # FILE_OPEN_IF or FILE_OPEN
        handle, _ = stack.enter_context(windows.pin_directory(handle, path, disposition))
        path /= section
        handle, _ = stack.enter_context(windows.pin_directory(handle, path, disposition))
        return path, handle

    def write_backup(self, stack, product, files, notify):
        path, parent = self.storage(stack, "Backups", create=True)
        date = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
        path /= f"{product.key}-{date}-{uuid4().hex}.zip"
        file, _, _ = stack.enter_context(windows.open_file(parent, path, create=True))
        notify(f"正在写入备份 {path}")
        archive.write(file, product, files)
        notify(f"备份已校验 {path}")
        return path

    def backup(self, product):
        with ExitStack() as stack:
            inventory = self.inventory(stack, product, for_backup=True)
            if not inventory.files:
                return None
            path = self.write_backup(stack, product, inventory.files, lambda _: None)
            inventory.check_unchanged()
            return path

    def clean(self, product, expected, notify, *, selected=None):
        with ExitStack() as source_stack:
            inventory = self.inventory(source_stack, product, for_delete=True)
            if not inventory.files or inventory.signature() != expected:
                raise windows.Unsafe("预览后文件或目录发生变化，请重新预览")
            names = set(inventory.files) if selected is None else set(selected)
            if not names or not names <= inventory.files.keys():
                raise windows.Unsafe("请从本次预览中选择文件")
            files = {name: inventory.files[name] for name in sorted(names)}
            with ExitStack() as backup_stack:
                path = self.write_backup(backup_stack, product, files, notify)
                self.require_inactive(product)
                inventory.check_unchanged()
                count = 0
                try:
                    for source in files.values():
                        inventory.check_file(source)
                        windows.mark_delete(source.handle, source.path)
                        source.file.close()
                        count += 1
                except (OSError, windows.Unsafe) as error:
                    raise windows.Unsafe(
                        f"清理中止，已处理 {count} 个文件。备份 {path}。原因 {error}"
                    ) from error
                return path, count

    def recover(self, name, restore=False):
        windows.check_name(name)
        if not name.casefold().endswith(".zip"):
            raise windows.Unsafe("请提供备份目录中的 ZIP 文件名")
        with ExitStack() as stack:
            path, handle = self.storage(stack, "Backups")
            file, _, _ = stack.enter_context(windows.open_file(handle, path / name))
            backup = stack.enter_context(zipfile.ZipFile(file))
            manifest = archive.verify(backup)
            if not restore:
                return len(manifest["files"])
            output, target = self.storage(stack, "Restored", create=True)
            output /= f"{manifest['product']}-{uuid4().hex}"
            try:
                archive.extract(backup, manifest, target, output)
            except (OSError, windows.Unsafe) as error:
                raise windows.Unsafe(f"恢复中断，已导出的部分文件位于 {output}。原因 {error}") from error
            return output
