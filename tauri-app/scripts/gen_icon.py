"""生成 AI Cleaner 应用图标（盾形标记，墨蓝底）。"""
import sys
from pathlib import Path
from PIL import Image, ImageDraw

out = Path(sys.argv[1] if len(sys.argv) > 1 else "icons/icon.ico")
out.parent.mkdir(parents=True, exist_ok=True)

S = 512
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(img)
d.rounded_rectangle([0, 0, S - 1, S - 1], radius=112, fill=(31, 58, 95, 255))

shield = [
    (S * 0.50, S * 0.16),
    (S * 0.80, S * 0.27),
    (S * 0.80, S * 0.55),
    (S * 0.50, S * 0.84),
    (S * 0.20, S * 0.55),
    (S * 0.20, S * 0.27),
]
d.polygon(shield, fill=(255, 255, 255, 255))

check = [(S * 0.37, S * 0.48), (S * 0.47, S * 0.58), (S * 0.65, S * 0.38)]
d.line(check, fill=(31, 58, 95, 255), width=34, joint="curve")

sizes = [(256, 256), (128, 128), (64, 64), (48, 48), (32, 32), (16, 16)]
img.save(out, format="ICO", sizes=sizes)
img.resize((256, 256), Image.LANCZOS).save(out.with_suffix(".png"))
print("written", out)
