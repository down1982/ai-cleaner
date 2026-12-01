import argparse
import sys
import zipfile
from contextlib import ExitStack

from . import VERSION, smoke, windows
from .catalog import PRODUCTS
from .cleaner import Cleaner


ERRORS = (OSError, windows.Unsafe, zipfile.BadZipFile, ValueError, RuntimeError)


def parse():
    parser = argparse.ArgumentParser(
        prog="AI Cleaner",
        description="预览已卸载 AI 应用的专属 MSIX 残留，并在备份校验后清理。",
    )
    parser.add_argument("--version", action="version", version=f"AI Cleaner {VERSION}")
    commands = parser.add_subparsers(dest="command", title="命令")
    commands.add_parser("scan", help="只读扫描所有受支持的应用")
    clean = commands.add_parser("clean", help="预览指定应用并等待手动确认")
    clean.add_argument("product", choices=PRODUCTS, help="软件标识")
    for command, description in (
        ("verify", "验证备份中的 ZIP、清单和全部文件"),
        ("restore", "验证并将文件导出到新的独立目录"),
    ):
        recover = commands.add_parser(command, help=description)
        recover.add_argument("backup", metavar="备份文件名", help="Backups 目录中的 ZIP 文件名")
    commands.add_parser("self-test", help="只用临时合成数据运行冒烟测试")
    args = parser.parse_args()
    if not args.command:
        parser.print_help()
    return args


def preview(cleaner, product):
    print(f"\n{product.label}")
    try:
        with ExitStack() as stack:
            result = cleaner.inventory(stack, product)
            signature = result.signature()
    except ERRORS as error:
        print(f"  跳过   {error}", flush=True)
        return None
    if not result.files:
        print("  未发现可清理的专属残留")
        return None
    print(f"  目录   {cleaner.local / 'Packages' / product.family}")
    print(f"  预览   {len(result.files)} 个文件，共 {result.total:,} 字节")
    for name, source in sorted(result.files.items()):
        print(f"    {name}  ({source.stamp[3]:,} 字节)")
    return signature


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    args = parse()
    try:
        if not args.command:
            return 0
        if args.command == "self-test":
            smoke.run()
            return 0
        cleaner = Cleaner(windows.local_appdata())
        if args.command == "scan":
            for product in PRODUCTS.values():
                preview(cleaner, product)
            return 0
        if args.command == "clean":
            product = PRODUCTS[args.product]
            expected = preview(cleaner, product)
            if expected is None:
                return 1
            if not sys.stdin.isatty():
                raise windows.Unsafe("确认清理需要交互式终端")
            token = f"CLEAN {product.key}"
            if input(f"确认该应用已卸载并同意清理时，请输入 {token}。按 Enter 取消。\n> ") != token:
                print("已取消")
                return 0
            path, count = cleaner.clean(product, expected, lambda message: print(message, flush=True))
            print(f"已处理 {count} 个文件。备份 {path}")
            return 0
        result = cleaner.recover(args.backup, restore=args.command == "restore")
        if args.command == "restore":
            print(f"已导出到独立目录 {result}")
        else:
            print(f"备份验证通过，共 {result} 个文件")
        return 0
    except (KeyboardInterrupt, EOFError):
        print("\n操作已中止。若已显示备份路径，请保留 ZIP 并运行 verify。", file=sys.stderr)
        return 130
    except ERRORS as error:
        print(f"操作未完成   {error}", file=sys.stderr)
        return 1
