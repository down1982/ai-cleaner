import json
import unittest
from dataclasses import replace
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import MagicMock, patch

from ai_cleaner import installed, uninstall, windows
from ai_cleaner.catalog import package_product


ROOT = Path(r"C:\Program Files")
SYSTEM = Path(r"C:\Windows\System32")
CODE = "{43C1A2B3-4242-4444-9999-1234567890AB}"
VENDOR = installed.App(("machine64", "fixture"), "Synthetic", "Synthetic Inc.", "1", "Win32",
                       location=r"C:\Program Files\Synthetic",
                       command=r'"C:\Program Files\Synthetic\unins000.exe"')
MSI = replace(VENDOR, key=("machine64", CODE.casefold()), kind="MSI")
FAMILY = "Synthetic.Example_0123456789abc"
FULL = "Synthetic.Example_1.0.0.0_x64__0123456789abc"


class LaunchTests(unittest.TestCase):
    def test_command_parsing_accepts_only_a_direct_in_scope_uninstaller(self):
        path = uninstall.vendor_path(VENDOR, (ROOT,))
        self.assertEqual(path, ROOT / "Synthetic" / "unins000.exe")
        for command in (
            VENDOR.command + " /quiet",
            r"C:\Program Files\Synthetic\unins000.exe",
            r'"\\server\share\uninstall.exe"',
            r'"\??\C:\Program Files\Synthetic\uninstall.exe"',
            r'"C:\Program Files\Synthetic\..\uninstall.exe"',
            r'"C:\Program Files\Synthetic\uninstall.exe:payload"',
            r'"C:\Program Files\Synthetic\uninstall.exe\"',
            r'"C:\Program Files\Other\uninstall.exe"',
            r'"C:\Program Files\Synthetic\powershell.exe"',
            r'"%ProgramFiles%\Synthetic\uninstall.exe"',
            "cmd /c anything",
        ):
            with self.subTest(command=command), self.assertRaises(windows.Unsafe):
                uninstall.vendor_path(replace(VENDOR, command=command), (ROOT,))
        for location in (r"C:\Program Files", r"C:\Program Files\Common Files\Synthetic",
                         r"C:\Program Files\WindowsApps\Synthetic", r"C:\Users\Alice\Documents"):
            with self.subTest(location=location), self.assertRaises(windows.Unsafe):
                uninstall.desktop_location(location, (ROOT,))

    def test_msi_matches_the_installed_product_and_scope(self):
        with (patch.object(uninstall, "msi_contexts", return_value=[4]) as contexts,
              patch.object(uninstall, "msi_property", return_value=MSI.name) as prop):
            self.assertEqual(uninstall.msi_code(MSI), CODE)
            for scope in ("user", "machine64"):
                contexts.return_value = [1, 4] if scope == "machine64" else [4]
                with self.assertRaises(windows.Unsafe):
                    uninstall.msi_code(replace(MSI, key=(scope, CODE.casefold())))
            contexts.return_value = [4]
            prop.return_value = "Different product"
            with self.assertRaises(windows.Unsafe):
                uninstall.msi_code(MSI)

    def test_msi_launch_uses_only_the_canonical_code_and_reports_result(self):
        service = uninstall.Uninstaller(Path("unused"))
        plan = uninstall.Plan(MSI, "msi", CODE)
        child = MagicMock()
        with (patch.object(service, "prepare", return_value=plan) as prepare,
              patch.object(uninstall, "msi_code", return_value=CODE),
              patch.object(installed, "system_path", return_value=SYSTEM),
              patch.object(installed, "start_process", return_value=child) as start,
              patch.object(service, "registration_present", return_value=True) as present,
              patch.object(service, "remember_restart") as remember):
            for code, state in ((0, "pending"), (1602, "cancelled"), (42, "failed"), (3010, "restart")):
                child.returncode = code
                self.assertEqual(service.uninstall(plan).state, state)
            remember.assert_called_once_with(MSI)
            present.return_value = False
            child.returncode = 0
            self.assertEqual(service.uninstall(plan).state, "removed")
            start.assert_called_with(SYSTEM / "msiexec.exe", ["/x", CODE, "/norestart"], cwd=SYSTEM)
            calls = start.call_count
            prepare.return_value = replace(plan, target="{00000000-0000-0000-0000-000000000000}")
            with self.assertRaises(windows.Unsafe):
                service.uninstall(plan)
            self.assertEqual(start.call_count, calls)

    def test_unsafe_vendor_routes_only_to_windows_ui(self):
        bad = replace(VENDOR, command=r"C:\Windows\System32\cmd.exe /c anything")
        service = uninstall.Uninstaller(Path("unused"))
        with (patch.object(uninstall, "require_standard_user"),
              patch.object(installed, "desktop_snapshot", return_value=installed.Snapshot((bad,))),
              patch.object(installed, "system_path", return_value=SYSTEM),
              patch.object(uninstall, "desktop_roots", return_value=(ROOT,)),
              patch.object(installed, "start_process") as start):
            start.return_value.poll.return_value = 0
            plan = service.prepare(bad)
            self.assertEqual(plan.kind, "settings")
            self.assertEqual(service.uninstall(plan).state, "external")
            start.assert_called_once_with(SYSTEM / "control.exe", [str(SYSTEM / "appwiz.cpl")], cwd=SYSTEM)

    def test_packages_filter_frameworks_protection_and_ambiguous_targets(self):
        row = {"Name": "Synthetic.Example", "Publisher": "CN=Fixture", "PackageFullName": FULL,
               "PackageFamilyName": FAMILY, "NonRemovable": False, "IsDevelopmentMode": False,
               "IsPartiallyStaged": False}
        app, = installed.package_rows([row])
        self.assertFalse(app.protected)
        self.assertEqual(app.family, FAMILY)
        self.assertFalse(installed.package_rows([dict(row, IsFramework=True)]))
        self.assertFalse(installed.package_rows([dict(row, PackageFullName=FULL + "'")]))
        self.assertTrue(installed.package_rows([row, row])[0].protected)
        for flag in ("NonRemovable", "IsDevelopmentMode", "IsPartiallyStaged"):
            missing = row.copy()
            del missing[flag]
            self.assertTrue(installed.package_rows([missing])[0].protected)
            for value in (True, None, 0, "False"):
                with self.subTest(flag=flag, value=value):
                    self.assertTrue(installed.package_rows([dict(row, **{flag: value})])[0].protected)
        bundle = dict(row, IsBundle=True, PackageFullName=FULL.replace("x64__", "neutral_~_"))
        target, = installed.package_rows([row, bundle])
        self.assertEqual(target.full_name, bundle["PackageFullName"])

    def test_powershell_projection_preserves_real_appx_status_fields(self):
        row = {"Name": "Synthetic.Example", "Publisher": "CN=Fixture", "PackageFullName": FULL,
               "PackageFamilyName": FAMILY, "NonRemovable": False, "IsFramework": False,
               "IsResourcePackage": False, "IsBundle": False, "IsDevelopmentMode": False,
               "IsPartiallyStaged": False}
        # Drive the shipped PowerShell projection with a fixture rather than querying any installed packages.
        query = r"Appx\Get-AppxPackage -PackageTypeFilter Main,Bundle"
        fixture = json.dumps([
            row,
            dict(row, Name="Synthetic.Staged", PackageFamilyName=FAMILY.replace("Example", "Staged"),
                 PackageFullName=FULL.replace("Example", "Staged"), IsPartiallyStaged=True),
            dict(row, Name="Synthetic.Unknown", PackageFamilyName=FAMILY.replace("Example", "Unknown"),
                 PackageFullName=FULL.replace("Example", "Unknown"), IsPartiallyStaged=None),
        ])
        start = installed.start_appx

        def synthetic_list(script):
            self.assertIn(query, script)
            return start(script.replace(query, "(ConvertFrom-Json -InputObject $env:AI_CLEANER_PACKAGE)"), fixture)

        with patch.object(installed, "start_appx", side_effect=synthetic_list):
            flags = {app.name: app.protected for app in installed.appx_snapshot()}
        self.assertEqual(flags, {"Synthetic.Example": False, "Synthetic.Staged": True, "Synthetic.Unknown": True})


class ResidueTests(unittest.TestCase):
    def test_desktop_estimate_is_read_only_and_shared_locations_are_skipped(self):
        with TemporaryDirectory(prefix="ai-cleaner-desktop-") as name:
            # The runner may spell TEMP with an 8.3 alias. Use the full spelling
            # required for a desktop path provided by an installation record.
            root = Path(name).resolve(strict=True)
            folder = root / "Synthetic"
            folder.mkdir()
            leftover = folder / "leftover.bin"
            leftover.write_bytes(b"1234")
            app = replace(VENDOR, location=str(folder))
            service = uninstall.Uninstaller(root)
            with (patch.object(service, "registration_present", return_value=False),
                  patch.object(uninstall, "desktop_roots", return_value=(root,)),
                  patch.object(installed, "desktop_snapshot", return_value=installed.Snapshot(())) as snapshot,
                  patch.object(uninstall, "require_standard_user")):
                preview = service.preview(app)
                self.assertEqual(preview.rows[0].size, 4)
                self.assertFalse(preview.rows[0].selectable)
                with self.assertRaises(windows.Unsafe):
                    service.clean(preview, [preview.rows[0].name])
                peer = replace(app, key=("user", "peer"), location=str(folder / "nested"), hidden=True)
                snapshot.return_value = installed.Snapshot((peer,))
                with patch.object(uninstall, "desktop_size") as size:
                    self.assertIsNone(service.preview(app).rows[0].size)
                    size.assert_not_called()
                self.assertEqual(leftover.read_bytes(), b"1234")

    def test_generic_msix_cleanup_verifies_and_restores_only_selected_files(self):
        with TemporaryDirectory(prefix="ai-cleaner-msix-") as name:
            root = Path(name)
            product = package_product(FAMILY)
            folder = root / "Packages" / FAMILY / "LocalState"
            folder.mkdir(parents=True)
            first, second = folder / "one.txt", folder / "two.txt"
            first.write_bytes(b"one")
            second.write_bytes(b"two")
            service = uninstall.Uninstaller(root)
            service.cleaner.status = lambda _: None
            with patch.object(uninstall, "require_standard_user"):
                preview = service.package_preview(product)
                with self.assertRaises(windows.Unsafe):
                    service.clean(preview, ["../other"])
                backup, count = service.clean(preview, ["LocalState/one.txt"])
            self.assertEqual(count, 1)
            self.assertFalse(first.exists())
            self.assertTrue(second.is_file())
            self.assertEqual(service.recover(backup.name, False), 1)
            restored = service.recover(backup.name, True)
            self.assertEqual((restored / "LocalState" / "one.txt").read_bytes(), b"one")


if __name__ == "__main__":
    unittest.main()
