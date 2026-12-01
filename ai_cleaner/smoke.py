from contextlib import ExitStack
from pathlib import Path
from tempfile import TemporaryDirectory

from .catalog import PRODUCTS
from .cleaner import Cleaner


def run():
    """Exercise the production archive/cleanup/recovery path on new test data only."""
    with TemporaryDirectory(prefix="ai-cleaner-smoke-") as temporary:
        local = Path(temporary)
        cleaner = Cleaner(local, status=lambda _: None)
        for product in PRODUCTS.values():
            package = local / "Packages" / product.family
            source = package / "LocalState" / "对话" / "会话.json"
            source.parent.mkdir(parents=True)
            contents = '{"fixture":"合成会话"}'.encode()
            source.write_bytes(contents)
            untouched = package / "TempState" / "保留.txt"
            untouched.parent.mkdir()
            untouched.write_text("preserve", encoding="utf-8")
            with ExitStack() as stack:
                preview = cleaner.inventory(stack, product)
                signature = preview.signature()
                if set(preview.files) != {"LocalState/对话/会话.json"}:
                    raise RuntimeError("合成预览结果不符")
            backup, count = cleaner.clean(product, signature, print)
            if count != 1 or source.exists() or not untouched.is_file():
                raise RuntimeError("合成清理结果不符")
            if cleaner.recover(backup.name) != 1:
                raise RuntimeError("合成备份校验结果不符")
            restored = cleaner.recover(backup.name, restore=True)
            if (restored / "LocalState" / "对话" / "会话.json").read_bytes() != contents:
                raise RuntimeError("合成恢复内容不符")
    print("合成冒烟测试通过")
