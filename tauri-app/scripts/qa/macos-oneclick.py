"""macOS live acceptance. Only touches a fresh synthetic HOME and its unique GUI job."""
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile
import time
import uuid

assert sys.platform == "darwin" and os.geteuid() != 0
cli = Path(sys.argv[1]).resolve(strict=True)
tmp = Path(sys.argv[2]).resolve(strict=True)
assert tmp.is_dir() and tmp.stat().st_uid == os.getuid()
home = Path(tempfile.mkdtemp(prefix="oneclick-", dir=tmp)).resolve()
apps = home / "Applications"
local = home / ".local/bin"
jobs = home / "Library/LaunchAgents"
support = home / "Library/Application Support"
out = support / "AI Cleaner"
for path in (apps, local, jobs, out):
    path.mkdir(parents=True, exist_ok=True)
env = dict(os.environ, HOME=str(home))
target = "dev.aicleaner.qa" + uuid.uuid4().hex[:12]
domain = "gui/" + str(os.getuid())


def write(path, data=b"unchanged", executable=False):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    if executable:
        path.chmod(0o700)
    return path


def app(name, bid):
    path = apps / (name + ".app")
    assert not path.exists()
    write(path / "Contents/Info.plist", plistlib.dumps({
        "CFBundleName": name, "CFBundleIdentifier": bid,
        "CFBundleShortVersionString": "1.0", "CFBundlePackageType": "APPL",
        "CFBundleExecutable": "worker"
    }))
    exe = path / "Contents/MacOS/worker"
    exe.parent.mkdir()
    shutil.copyfile("/bin/sleep", exe)
    exe.chmod(0o700)
    return path, exe


def invoke(*args, succeeds=True):
    p = subprocess.run([str(cli), *args], capture_output=True, env=env, text=True, timeout=75)
    if (p.returncode == 0) != succeeds:
        raise AssertionError((args[:3], p.returncode, p.stderr[-450:], p.stdout[-1000:]))
    return p.stdout


def plan(bid):
    report = json.loads(invoke("uninstall-and-clean", "macapp|" + bid, "--dry-run", "--json"))
    p = report["reports"][0]["plan"]
    assert p["blocked"] is None, p
    assert all(str(i["path"]).startswith(str(home)+"/") for i in p["entries"])
    return p, {Path(i["path"]): i["kind"] for i in p["entries"]}


def confirm(bid, token):
    r = json.loads(invoke("uninstall-and-clean", "macapp|" + bid, "--confirm", "--json", "--plan-token", token))
    assert r["ok"], r
    receipt = r["reports"][0]["receipt"]
    folder = Path(receipt["quarantine"])
    assert folder.parent == out / "Quarantine" and folder.stat().st_mode & 0o077 == 0
    meta = json.loads((folder / "manifest.json").read_text())
    assert all((folder / i["stored"]).exists() or (folder / i["stored"]).is_symlink() for i in meta["items"])
    assert all(not os.path.lexists(i["original"]) for i in meta["items"])
    if receipt["backup"]:
        invoke("verify", receipt["backup"]["zipPath"])
    return receipt


def ctl(*args, check=True):
    return subprocess.run(["/bin/launchctl", *args], capture_output=True, text=True, check=check, timeout=12)


# Never let real installations become test targets, even on hosts that have them.
real = json.loads(subprocess.check_output([str(cli), "list-apps", "--json"], text=True))
real_ids = {r["id"] for r in real["apps"]}
for bid in ["com.nousresearch.hermes.setup", "app.openbot.desktop", "com.tencent.workbuddy.mac", target]:
    assert "macapp|" + bid not in real_ids
for name in ["ai.hermes.gateway", "local.openbot.antigravity-cli"]:
    assert ctl("print", domain + "/" + name, check=False).returncode != 0
assert not ctl("getenv", "OPENBOT_ANTIGRAVITY_PATH", check=False).stdout.strip()

# No startup item is installed outside the temporary HOME.
pkg, exe = app("样本 Agent", target)
label = target + ".worker"
plist = write(jobs / (label + ".plist"), plistlib.dumps({
    "Label": label, "ProgramArguments": [str(exe), "180"], "RunAtLoad": True,
}))
link = local / "worker"
link.symlink_to(exe)
other = write(jobs / (label+".other.plist"), plistlib.dumps({
    "Label": label+".other", "ProgramArguments": ["/bin/sleep", "60"],
}))
pref = write(home / "Library/Preferences" / (target + ".plist"))
job_id = domain + "/" + label
assert ctl("print",job_id,check=False).returncode != 0
ctl("bootstrap", domain, str(plist))
try:
    for _ in range(40):
        if "pid = " in ctl("print", job_id).stdout:
            break
        time.sleep(.1)
    else:
        raise AssertionError("dedicated GUI job did not start")
    p, rows = plan(target)
    assert rows[plist] == "agent" and rows[link] == "command" and other not in rows, p
    assert pref.is_file() and link.is_symlink() and ctl("print", job_id).returncode == 0
    # A program must not be removed when its approval became stale.
    write(pref, b"updated")
    invoke("uninstall-and-clean", "macapp|"+target, "--confirm", "--plan-token", p["token"], succeeds=False)
    assert pref.read_bytes() == b"updated" and pkg.is_dir() and ctl("print", job_id).returncode == 0
    p, rows = plan(target)
    report = confirm(target, p["token"])
    assert report["stoppedJobs"] == 1 and not pkg.exists() and not plist.exists() and not pref.exists()
    assert not link.is_symlink() and other.exists() and ctl("print", job_id, check=False).returncode != 0
    print("PASS live GUI LaunchAgent, CLI link, exact match, changed preview, reversible moves, ZIP verify",flush=True)
finally:
    active = ctl("print", job_id, check=False)
    if active.returncode == 0 and str(plist) in active.stdout:
        ctl("bootout", job_id)

# Shared runtime, ordinary user projects, hard links, sibling runtime, and shell consumers.
bid = "com.tencent.workbuddy.mac"
pkg, _ = app("WorkBuddy", bid)
private = home / ".workbuddy"
py = write(private / "binaries/python/bin/python3", b"shared runtime", True)
consumer = write(local / "keyring", ("#!"+str(py)+"\n").encode(), True)
node = write(private / "binaries/node/bin/node", b"private runtime", True)
user_file = write(private / "projects/客户工作区/记录.txt")
hard = write(private / "editor-sdk-static-cache/data")
os.link(hard, home / "external-reference")
p, rows = plan(bid)
assert rows[private / "binaries/python"] == "keep" and rows[private / "binaries/node"] == "runtime",p
assert rows[hard.parent] == "keep" and rows[private] == "keep"
# Change only the dependency graph, not the target. A stale plan cannot win.
extra = write(local / "outside", ("#!"+str(node)+"\n").encode(), True)
invoke("uninstall-and-clean","macapp|"+bid,"--confirm","--plan-token",p["token"],succeeds=False)
assert node.exists() and pkg.exists()
extra.unlink()
p, _ = plan(bid)
confirm(bid,p["token"])
assert py.read_bytes() == b"shared runtime" and consumer.exists() and user_file.read_bytes() == b"unchanged"
assert (home / "external-reference").samefile(hard) and not node.exists()
print("PASS shared Python retained, private Node isolated, consumer added after preview blocked, workspace and hard link preserved",flush=True)

# Validate the exact gateway and the independent environment bridge using
# offline plists. Neither real job nor real environment variable is created.
hermes, _ = app("Hermes", "com.nousresearch.hermes.setup")
openbot, _ = app("OpenBot", "app.openbot.desktop")
runtime = home / ".hermes/hermes-agent"
tool = write(runtime / ".hermes/bin/hermes", b"synthetic", True)
wrapper = write(local / "hermes", ('#!/bin/sh\nexec "' + str(tool) + '" "$@"\n').encode(), True)
gateway = write(jobs / "ai.hermes.gateway.plist", plistlib.dumps({
    "Label": "ai.hermes.gateway", "ProgramArguments": ["/usr/bin/osascript", "-l", "JavaScript", "-e", str(tool)+" gateway run"],
    "WorkingDirectory":str(home/".hermes"),
}))
agy = write(local / "agy", b"do not change", True)
bridge = write(jobs / "local.openbot.antigravity-cli.plist",plistlib.dumps({
    "Label":"local.openbot.antigravity-cli",
    "ProgramArguments":["/bin/launchctl","setenv","OPENBOT_ANTIGRAVITY_PATH",str(agy)]
}))
repo = write(private / "projects/other/.git/HEAD")
db = write(home / ".hermes/state.db")
git = write(support / "OpenBot/nested/.git/HEAD")
p, rows = plan("com.nousresearch.hermes.setup")
assert rows[wrapper] == "command" and rows[gateway] == "agent" and rows[runtime] == "runtime",p
p, rows = plan("app.openbot.desktop")
assert rows[bridge]=="agent" and rows[support / "OpenBot"]=="keep",p
invoke("uninstall-and-clean","Hermes","OpenBot","--confirm","--dry-run",succeeds=False)
invoke("uninstall-and-clean","Hermes","Nonexistent "+target,"--confirm",succeeds=False)
assert hermes.exists() and openbot.exists() and wrapper.exists()
batch = json.loads(invoke("uninstall-and-clean","Hermes","OpenBot","--confirm","--json"))
assert batch["ok"] and len(batch["reports"])==2
assert all(not p.exists() for p in [hermes,openbot,gateway,bridge,wrapper,runtime])
assert db.exists() and git.exists() and repo.exists() and agy.read_bytes()==b"do not change"
print("PASS one CLI call, two apps, three dedicated entry points, external agy and git preserved",flush=True)

# Force archive creation failure after staging. Files must be put back.
bid = target + ".rollback"
pkg, exe = app("Rollback",bid)
pref = write(home / "Library/Preferences" / (bid+".plist"))
shortcut = local / "worker"
shortcut.symlink_to(exe)
blocked = home / "blocked"
blocked.mkdir(mode=0o500)
write(out / "config.json", json.dumps({"backupDir":str(blocked / "Backups")}).encode())
existing = set((out / "Quarantine").iterdir())
try:
    invoke("uninstall-and-clean", "macapp|"+bid,"--confirm",succeeds=False)
finally:
    blocked.chmod(0o700)
after = set((out / "Quarantine").iterdir()) - existing
assert len(after)==1 and [i.name for i in next(iter(after)).iterdir()]==["manifest.json"]
assert pkg.is_dir() and shortcut.resolve()==exe and pref.read_bytes()==b"unchanged"
print("PASS archive write failure after staging rolls back app and entry point",flush=True)
print("PASS macOS live acceptance",home.name)
