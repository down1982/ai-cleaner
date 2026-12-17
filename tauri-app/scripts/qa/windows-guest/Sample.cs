// A per-user test installer and uninstaller. Compiled inside the disposable guest.
// Every operation has a fixed target. No directory recursion or user-supplied paths.
using System;
using System.IO;
using System.Diagnostics;
using System.Security.Principal;
using Microsoft.Win32;
using System.Threading;

internal static class LabSample {
    const string Run = "@RUN@";
    const string Machine = "@MACHINE@";
    const string User = "验收用户";
    const string KeyRoot = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\AICLab-";
    // The UI deliberately inherits a throwaway LOCALAPPDATA. The installed copy
    // lives under the real lab account and must never follow that environment.
    static readonly string Base = Path.GetDirectoryName(Process.GetCurrentProcess().MainModule.FileName);
    static readonly string Tool = Path.Combine(Base, "Sample Setup.exe");

    static bool InLab() {
        if (!String.Equals(Environment.MachineName, Machine, StringComparison.OrdinalIgnoreCase) ||
            !String.Equals(WindowsIdentity.GetCurrent().Name, Machine + "\\" + User, StringComparison.OrdinalIgnoreCase) ||
            !String.Equals(Base, @"C:\Users\验收用户\AppData\Local\AIC-Lab-" + Run, StringComparison.OrdinalIgnoreCase) ||
            !String.Equals(Process.GetCurrentProcess().MainModule.FileName, Tool, StringComparison.OrdinalIgnoreCase) ||
            !File.Exists(@"C:\Windows\AIC-Lab\identity.json") ||
            !File.ReadAllText(@"C:\Windows\AIC-Lab\identity.json").Contains(Run) ||
            !String.Equals((string) Registry.GetValue(@"HKEY_LOCAL_MACHINE\HARDWARE\DESCRIPTION\System\BIOS",
                "SystemManufacturer", ""), "VMware, Inc.", StringComparison.OrdinalIgnoreCase)) return false;
        return true;
    }
    static void CheckFolder(string path) {
        for (DirectoryInfo d = new DirectoryInfo(path); d != null; d = d.Parent) {
            if (d.Exists && (d.Attributes & FileAttributes.ReparsePoint) != 0)
                throw new IOException("Lab folders must not redirect.");
        }
    }
    static int Main(string[] args) {
        if (args.Length != 3) return 98;
        if (args[2] != Run) return 99;
        if (!InLab()) return 90;
        string mode = args[0], tag = args[1];
        if (tag != "primary" && tag != "delayed" && tag != "old") return 91;
        string key = KeyRoot + Run + "-" + tag;
        string title = "AIC QA EXE " + Run + " " + tag;
        string folder = Path.Combine(Base, "测试 程序 " + tag);
        string binary = Path.Combine(folder, "Sample.exe");
        string data = Path.Combine(folder, "sample.txt");
        string log = Path.Combine(Base, tag + ".receipt");
        string command = "\"" + Tool + "\" /remove " + tag + " " + Run;
        try {
            CheckFolder(folder);
            if (mode == "/install") {
                if (Directory.Exists(folder) || Registry.CurrentUser.OpenSubKey(key) != null) return 92;
                Directory.CreateDirectory(folder);
                File.Copy(Tool, binary, false);
                File.WriteAllText(data, Run);
                using (RegistryKey entry = Registry.CurrentUser.CreateSubKey(key)) {
                    entry.SetValue("DisplayName", title);
                    entry.SetValue("DisplayVersion", "1.0.0");
                    entry.SetValue("Publisher", "AI Cleaner QA");
                    entry.SetValue("DisplayIcon", binary);
                    entry.SetValue("UninstallString", command);
                    entry.SetValue("InstallLocation", folder);
                    entry.SetValue("EstimatedSize", 12, RegistryValueKind.DWord);
                }
                return 0;
            }
            if (mode != "/remove" && mode != "/finish") return 93;
            using (RegistryKey entry = Registry.CurrentUser.OpenSubKey(key)) {
                if (entry == null || (string)entry.GetValue("UninstallString") != command ||
                    (string)entry.GetValue("DisplayName") != title ||
                    (string)entry.GetValue("InstallLocation") != folder || File.ReadAllText(data) != Run) return 94;
            }
            string scenario = File.ReadAllText(Path.Combine(Base, tag + ".mode")).Trim();
            File.AppendAllText(log, mode + " " + scenario + "\n");
            if (scenario == "cancel") return 1602;
            if (scenario == "failure") return 1603;
            if (scenario == "nochange") return 0;
            if (scenario == "late" && mode == "/remove") {
                Process.Start(new ProcessStartInfo(Tool, "/finish " + tag + " " + Run) {
                    UseShellExecute = false, CreateNoWindow = true
                });
                return 0;
            }
            if (mode == "/finish" && scenario == "late") Thread.Sleep(6000);
            if ((scenario != "success" && scenario != "late") || !InLab()) return 95;
            CheckFolder(folder);
            if (File.ReadAllText(data) != Run) return 96;
            File.Delete(data);
            File.Delete(binary);
            Directory.Delete(folder, false);
            Registry.CurrentUser.DeleteSubKey(key, true);
            File.AppendAllText(log, "removed " + Run + "\n");
            return 0;
        } catch (Exception error) {
            File.AppendAllText(log, error.GetType().Name + "\n");
            return 97;
        }
    }
}
