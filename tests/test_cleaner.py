import hashlib
import json
import os
import stat
import subprocess
import sys
import unittest
import zipfile
from contextlib import ExitStack
from ctypes import set_last_error
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from ai_cleaner import VERSION, archive, smoke, windows
from ai_cleaner.catalog import PRODUCTS, blocked_reason
from ai_cleaner.cleaner import Cleaner, PackageActive


class CleanerTests(unittest.TestCase):
    def setUp(self):
        temporary = TemporaryDirectory(prefix="ai-cleaner-tests-")
        self.addCleanup(temporary.cleanup)
        self.local = Path(temporary.name)
        self.cleaner = Cleaner(self.local, status=lambda _: None)
        self.product = PRODUCTS["codex"]
        self.package = self.local / "Packages" / self.product.family
        self.root = self.package / "LocalState"
        self.root.mkdir(parents=True)
        self.source = self.root / "session.jsonl"
        self.source.write_bytes(b"synthetic")

    def preview(self):
        with ExitStack() as stack:
            return self.cleaner.inventory(stack, self.product).signature()

    def clean(self, signature, notify=lambda _: None):
        return self.cleaner.clean(self.product, signature, notify)

    def test_end_to_end_both_products(self):
        smoke.run()

    def test_inventory_is_exact_and_read_only(self):
        shared = self.local / ".codex"
        shared.mkdir()
        (shared / self.source.name).write_bytes(b"shared")
        other = self.package.with_name(self.product.family + "-other") / "LocalState"
        other.mkdir(parents=True)
        (other / self.source.name).write_bytes(b"unknown")
        files, _ = self.preview()
        self.assertEqual(set(files), {"LocalState/session.jsonl"})
        self.assertTrue(self.source.exists())
        self.assertFalse((self.local / "AI Cleaner").exists())
        self.clean(self.preview())
        self.assertEqual((shared / self.source.name).read_bytes(), b"shared")
        self.assertEqual((other / self.source.name).read_bytes(), b"unknown")

    def test_missing_package(self):
        with ExitStack() as stack:
            self.assertEqual(self.cleaner.inventory(stack, PRODUCTS["claude"]).files, {})

    def test_installed_running_and_detection_error(self):
        for installed, running in ((True, False), (False, True)):
            with self.subTest(installed=installed, running=running):
                with (
                    patch.object(windows, "package_registered", return_value=installed),
                    patch.object(windows, "product_running", return_value=running),
                ):
                    self.cleaner.status = blocked_reason
                    with self.assertRaises(PackageActive):
                        self.preview()
        with patch.object(windows, "package_registered", side_effect=OSError("query failed")):
            with self.assertRaises(OSError):
                self.preview()
        self.assertTrue(self.source.exists())

    def test_process_query_protects_matching_names_and_package_identity(self):
        def first(_, entry):
            entry._obj.name = "CODEX.EXE"
            entry._obj.pid = 123
            return True

        def process_package(_, __, buffer):
            buffer.value = self.product.family.upper()
            return 0

        with (patch.object(windows, "process_snapshot", return_value=11),
              patch.object(windows, "first_process", side_effect=first),
              patch.object(windows, "open_process", return_value=22) as open_process,
              patch.object(windows, "process_package", side_effect=process_package),
              patch.object(windows, "close_handle") as close_handle):
            self.assertTrue(windows.product_running(self.product.family, self.product.executables))
            open_process.assert_not_called()
            close_handle.assert_called_once_with(11)

            close_handle.reset_mock()
            self.assertTrue(windows.product_running(self.product.family, ()))
            self.assertEqual([call.args for call in close_handle.call_args_list], [(22,), (11,)])

    def test_process_query_reports_enumeration_failures(self):
        def stop(error):
            def call(*_):
                set_last_error(error)
                return False
            return call

        args = self.product.family, ()
        with (patch.object(windows, "process_snapshot", return_value=11),
              patch.object(windows, "first_process", return_value=True) as first,
              patch.object(windows, "open_process", return_value=None),
              patch.object(windows, "next_process", side_effect=stop(18)) as next_process,
              patch.object(windows, "close_handle") as close_handle):
            self.assertFalse(windows.product_running(*args))
            next_process.side_effect = stop(5)
            with self.assertRaisesRegex(windows.Unsafe, "无法核对 Windows 进程状态.*WinError 5"):
                windows.product_running(*args)
            first.side_effect = stop(5)
            with self.assertRaisesRegex(windows.Unsafe, "无法核对 Windows 进程状态.*WinError 5"):
                windows.product_running(*args)
            self.assertEqual([call.args for call in close_handle.call_args_list], [(11,), (11,), (11,)])

    def test_changed_after_preview(self):
        for action in (
            lambda: self.source.write_bytes(b"edited"),
            lambda: self.source.with_suffix(".another").write_bytes(b"new"),
            lambda: self.source.unlink(),
        ):
            with self.subTest(action=action):
                signature = self.preview()
                action()
                with self.assertRaisesRegex(windows.Unsafe, "预览后"):
                    self.clean(signature)
        self.assertFalse((self.local / "AI Cleaner").exists())

    def test_locked_source_rejects_writer_and_rename(self):
        with ExitStack() as stack:
            inventory = self.cleaner.inventory(stack, self.product, for_delete=True)
            self.assertEqual(len(inventory.files), 1)
            with self.assertRaises(PermissionError):
                self.source.write_bytes(b"try")
            with self.assertRaises(PermissionError):
                self.root.rename(self.root.with_name("renamed"))
        self.assertEqual(self.source.read_bytes(), b"synthetic")

    def test_existing_writer_rejects_preview(self):
        with self.source.open("ab"):
            with self.assertRaises(PermissionError):
                self.preview()

    def test_hardlink_rejects_entire_product(self):
        os.link(self.source, self.local / "shared.jsonl")
        with self.assertRaisesRegex(windows.Unsafe, "硬链接"):
            self.preview()
        self.assertTrue(self.source.exists())

    def test_alternate_stream_rejects_entire_product(self):
        with open(f"{self.source}:extra", "wb") as stream:
            stream.write(b"extra data")
        with self.assertRaisesRegex(windows.Unsafe, "备用数据流"):
            self.preview()

    def test_read_only_rejects_entire_product(self):
        self.source.chmod(stat.S_IREAD)
        self.addCleanup(self.source.chmod, stat.S_IWRITE)
        with self.assertRaisesRegex(windows.Unsafe, "只读"):
            self.preview()

    def junction(self, link, target):
        subprocess.run(
            ["cmd.exe", "/d", "/c", "mklink", "/J", str(link), str(target)],
            check=True, capture_output=True,
        )

    def test_reparse_point_in_source_ancestor_and_subtree(self):
        external = self.local / "external"
        external.mkdir()
        sentinel = external / "sentinel"
        sentinel.write_bytes(b"outside")
        inside = self.root / "link"
        self.junction(inside, external)
        with self.assertRaises(windows.Unsafe):
            self.preview()
        inside.rmdir()
        self.root.rename(self.package / "moved")
        self.junction(self.root, external)
        with self.assertRaises((windows.Unsafe, OSError)):
            self.preview()
        self.assertEqual(sentinel.read_bytes(), b"outside")

    def test_reparse_point_in_backup_storage(self):
        external = self.local / "external"
        external.mkdir()
        self.junction(self.local / "AI Cleaner", external)
        with self.assertRaises((windows.Unsafe, OSError)):
            self.clean(self.preview())
        self.assertEqual(list(external.iterdir()), [])
        self.assertTrue(self.source.exists())

    def test_archive_verification_failure_preserves_source(self):
        with patch.object(archive, "verify", side_effect=windows.Unsafe("bad archive")):
            with self.assertRaisesRegex(windows.Unsafe, "bad archive"):
                self.clean(self.preview())
        self.assertEqual(self.source.read_bytes(), b"synthetic")

    def test_new_file_during_backup_or_reinstall_blocks_deletion(self):
        new = self.root / "new"
        signature = self.preview()
        with self.assertRaisesRegex(windows.Unsafe, "目录内容发生变化"):
            self.clean(signature, lambda _: new.write_bytes(b"new"))
        self.assertTrue(new.exists())
        self.assertTrue(self.source.exists())
        signature = self.preview()
        self.cleaner.status = lambda _: None

        def reinstall(_):
            self.cleaner.status = lambda _: "registered again"

        with self.assertRaisesRegex(windows.Unsafe, "registered again"):
            self.clean(signature, reinstall)
        self.assertTrue(self.source.exists())

    def test_partial_delete_keeps_complete_backup(self):
        second = self.root / "second"
        second.write_bytes(b"another")
        mark = windows.mark_delete

        def fail_second(handle, path):
            if path == self.source:
                raise PermissionError("denied")
            mark(handle, path)

        with patch.object(windows, "mark_delete", side_effect=fail_second):
            with self.assertRaisesRegex(windows.Unsafe, "已处理 1 个文件"):
                self.clean(self.preview())
        self.assertFalse(second.exists())
        self.assertTrue(self.source.exists())
        backup, = (self.local / "AI Cleaner" / "Backups").glob("*.zip")
        self.assertEqual(self.cleaner.recover(backup.name), 2)

    def make_backup(self, rows, members):
        path = self.local / "AI Cleaner" / "Backups" / "test.zip"
        path.parent.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(path, "w") as backup:
            backup.writestr("manifest.json", json.dumps({
                "format": 1, "product": self.product.key, "family": self.product.family,
                "files": rows,
            }))
            for name, data in members.items():
                backup.writestr(name, data)
        return path

    def test_restore_rejects_escape_case_alias_and_extra_member(self):
        for paths in (
            ["LocalState/../../escape"],
            ["LocalState/C:/escape"],
            ["LocalState/con.txt"],
            ["LocalState/a", "LocalState/A"],
            ["LocalState/a", "LocalState/a/child"],
            ["LocalState/valid"],
        ):
            with self.subTest(paths=paths):
                digest = hashlib.sha256(b"abc").hexdigest()
                rows = [{"path": name, "size": 3, "sha256": digest} for name in paths]
                members = {f"data/{name}": b"abc" for name in paths}
                if paths == ["LocalState/valid"]:
                    members["extra"] = b"outside manifest"
                backup = self.make_backup(rows, members)
                with self.assertRaises(windows.Unsafe):
                    self.cleaner.recover(backup.name, restore=True)
                self.assertFalse((self.local / "AI Cleaner" / "Restored").exists())

    def test_restore_rejects_digest_mismatch_and_broken_zip(self):
        name = "LocalState/session"
        backup = self.make_backup(
            [{"path": name, "size": 3, "sha256": "0" * 64}],
            {f"data/{name}": b"abc"},
        )
        with self.assertRaisesRegex(windows.Unsafe, "SHA-256"):
            self.cleaner.recover(backup.name, restore=True)
        backup.write_bytes(b"broken zip")
        with self.assertRaises(zipfile.BadZipFile):
            self.cleaner.recover(backup.name)
        self.assertFalse((self.local / "AI Cleaner" / "Restored").exists())

    def test_cli_help_and_version(self):
        for flag, expected in (("--help", "self-test"), ("--version", f"AI Cleaner {VERSION}")):
            process = subprocess.run(
                [sys.executable, "ai-cleaner.py", flag], check=True, capture_output=True,
            )
            self.assertIn(expected.encode(), process.stdout)


if __name__ == "__main__":
    unittest.main()
