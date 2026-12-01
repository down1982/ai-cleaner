from pathlib import Path

root = Path(SPECPATH).parent
cli = Analysis([str(root / "ai-cleaner.py")], pathex=[str(root)])
gui = Analysis([str(root / "ai-cleaner-gui.py")], pathex=[str(root)])

console = EXE(PYZ(cli.pure), cli.scripts, [], exclude_binaries=True,
              name="AI-Cleaner", console=True, upx=False)
window = EXE(PYZ(gui.pure), gui.scripts, [], exclude_binaries=True,
             name="AI-Cleaner-GUI", console=False, upx=False)
release = COLLECT(console, window, cli.binaries, cli.datas, gui.binaries, gui.datas,
                  name="AI-Cleaner", upx=False)
