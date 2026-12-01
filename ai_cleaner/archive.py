"""Verified ZIP format shared by cleanup and recovery."""

import hashlib
import json
import os
import zipfile
from contextlib import ExitStack

from . import windows
from .catalog import FAMILY, STATE_DIRECTORIES, package_product

MAX_FILES = 2048
MAX_DIRECTORIES = 2048
MAX_DEPTH = 32
MAX_BYTES = 2 * 1024**3
MAX_MANIFEST = 8 * 1024**2
CHUNK = 1024**2
MANIFEST = "manifest.json"


def copy_and_hash(source, length, destination=None):
    digest = hashlib.sha256()
    remaining = length
    while remaining:
        chunk = source.read(min(CHUNK, remaining))
        if not chunk:
            raise windows.Unsafe("文件长度与清单不符")
        digest.update(chunk)
        if destination is not None:
            destination.write(chunk)
        remaining -= len(chunk)
    if source.read(1):
        raise windows.Unsafe("文件长度与清单不符")
    return digest.hexdigest()


def write(file, product, sources):
    rows = []
    with zipfile.ZipFile(file, "w", zipfile.ZIP_DEFLATED, compresslevel=3) as archive:
        for name, source in sorted(sources.items()):
            size = source.stamp[3]
            with archive.open(f"data/{name}", "w", force_zip64=True) as destination:
                digest = copy_and_hash(source.file, size, destination)
            rows.append({"path": name, "size": size, "sha256": digest})
        manifest = {
            "format": 2 if product.key == "msix" else 1,
            "product": product.key, "family": product.family, "files": rows,
        }
        archive.writestr(MANIFEST, json.dumps(manifest, ensure_ascii=False).encode("utf-8"))
    file.flush()
    os.fsync(file.fileno())
    file.seek(0)
    with zipfile.ZipFile(file) as archive:
        if verify(archive) != manifest:
            raise windows.Unsafe("备份清单与原始数据不一致")


def register_path(name, nodes):
    if not isinstance(name, str):
        raise windows.Unsafe("备份清单路径格式无效")
    parts = name.split("/")
    if not 2 <= len(parts) <= MAX_DEPTH or parts[0] not in STATE_DIRECTORIES:
        raise windows.Unsafe(f"备份路径超出允许范围 {name!r}")
    prefix = []
    for index, part in enumerate(parts):
        prefix.append(windows.check_name(part))
        path = "/".join(prefix)
        folded = path.casefold()
        node = (path, index == len(parts) - 1)
        previous = nodes.setdefault(folded, node)
        if previous != node:
            raise windows.Unsafe(f"备份包含重复或冲突的路径 {name!r}")


def verify(archive):
    names = archive.namelist()
    expected = {MANIFEST}
    if (
        len(names) > MAX_FILES + 1 or len(set(names)) != len(names) or MANIFEST not in names
        or archive.getinfo(MANIFEST).file_size > MAX_MANIFEST
        or any(info.orig_filename != info.filename for info in archive.infolist())
    ):
        raise windows.Unsafe("ZIP 条目或清单大小无效")
    manifest = json.loads(archive.read(MANIFEST))
    if (
        not isinstance(manifest, dict) or set(manifest) != {"format", "product", "family", "files"}
        or type(manifest["format"]) is not int or manifest["format"] not in {1, 2}
        or not isinstance(manifest["product"], str) or not isinstance(manifest["family"], str)
        or not FAMILY.fullmatch(manifest["family"])
    ):
        raise windows.Unsafe("无法识别备份格式或软件包标识")
    product = package_product(manifest["family"])
    if (manifest["product"] != product.key or manifest["family"] != product.family
            or manifest["format"] != (2 if product.key == "msix" else 1)):
        raise windows.Unsafe("备份产品与软件包标识不匹配")
    rows = manifest["files"]
    if not isinstance(rows, list) or not 0 < len(rows) <= MAX_FILES:
        raise windows.Unsafe("备份文件清单长度无效")
    nodes = {}
    total = 0
    for row in rows:
        if not isinstance(row, dict) or set(row) != {"path", "size", "sha256"}:
            raise windows.Unsafe("文件清单格式无效")
        size = row["size"]
        if type(size) is not int or not 0 <= size <= MAX_BYTES - total:
            raise windows.Unsafe("文件大小超出限制")
        total += size
        register_path(row["path"], nodes)
        member = f"data/{row['path']}"
        if member in expected or member not in names or archive.getinfo(member).file_size != size:
            raise windows.Unsafe("ZIP 条目与清单不匹配")
        expected.add(member)
    if expected != set(names):
        raise windows.Unsafe("ZIP 包含清单之外的文件")
    if len(nodes) - len(rows) > MAX_DIRECTORIES:
        raise windows.Unsafe("备份目录数量超出限制")
    for row in rows:
        with archive.open(f"data/{row['path']}") as source:
            if copy_and_hash(source, row["size"]) != row["sha256"]:
                raise windows.Unsafe(f"SHA-256 不匹配 {row['path']!r}")
    return manifest


def extract(archive, manifest, parent, output):
    # The fresh destination and all ancestors are addressed by pinned handles.
    # Exact directory names are cached, so an 8.3 alias cannot reopen a peer.
    with ExitStack() as stack:
        root, _ = stack.enter_context(windows.pin_directory(parent, output, disposition=2))
        directories = {output: root}
        for row in manifest["files"]:
            *parts, filename = row["path"].split("/")
            path = output
            for part in parts:
                previous, path = path, path / part
                if path not in directories:
                    handle, _ = stack.enter_context(
                        windows.pin_directory(directories[previous], path, disposition=2)
                    )
                    directories[path] = handle
            with (
                archive.open(f"data/{row['path']}") as source,
                windows.open_file(directories[path], path / filename, create=True) as (file, _, _)
            ):
                if copy_and_hash(source, row["size"], file) != row["sha256"]:
                    raise windows.Unsafe(f"恢复时校验失败 {row['path']!r}")
                file.flush()
                os.fsync(file.fileno())
