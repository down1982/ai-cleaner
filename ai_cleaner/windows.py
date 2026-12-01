"""Windows path, sharing and file-identity primitives."""

import ctypes as c
import msvcrt
import os
from contextlib import contextmanager
from ctypes import wintypes as w
from pathlib import Path
from uuid import UUID


class Unsafe(Exception):
    pass


kernel = c.WinDLL("kernel32", use_last_error=True)
shell = c.WinDLL("shell32", use_last_error=True)
ole = c.WinDLL("ole32")
ntdll = c.WinDLL("ntdll")
INVALID_HANDLE = c.c_void_p(-1).value

READ = 0x80000000
WRITE = 0x40000000
DELETE = 0x10000
LIST_DIRECTORY = 1
READ_ATTRIBUTES = 0x80
SYNCHRONIZE = 0x100000
SHARE_READ = 1
SHARE_WRITE = 2
OPEN_EXISTING = 3

DIRECTORY = 0x10
UNSAFE_ATTRIBUTES = (
    0x400       # reparse point
    | 0x1000    # offline
    | 0x4000    # encrypted
    | 0x40000   # recall on open
    | 0x400000  # recall on data access
)


class FileInfo(c.Structure):
    _fields_ = [
        ("attributes", w.DWORD),
        ("created", w.FILETIME),
        ("accessed", w.FILETIME),
        ("written", w.FILETIME),
        ("volume", w.DWORD),
        ("size_high", w.DWORD),
        ("size_low", w.DWORD),
        ("links", w.DWORD),
        ("index_high", w.DWORD),
        ("index_low", w.DWORD),
    ]


class BasicInfo(c.Structure):
    _fields_ = [
        ("created", c.c_int64),
        ("accessed", c.c_int64),
        ("written", c.c_int64),
        ("changed", c.c_int64),
        ("attributes", w.DWORD),
    ]


class ProcessEntry(c.Structure):
    _fields_ = [
        ("size", w.DWORD),
        ("usage", w.DWORD),
        ("pid", w.DWORD),
        ("heap", c.c_size_t),
        ("module", w.DWORD),
        ("threads", w.DWORD),
        ("parent", w.DWORD),
        ("priority", w.LONG),
        ("flags", w.DWORD),
        ("name", w.WCHAR * 260),
    ]


class FileStreamInfo(c.Structure):
    _fields_ = [
        ("next_offset", w.DWORD),
        ("name_bytes", w.DWORD),
        ("size", c.c_int64),
        ("allocation", c.c_int64),
        ("name", w.WCHAR * 1),
    ]


class UnicodeString(c.Structure):
    _fields_ = [("length", w.USHORT), ("capacity", w.USHORT), ("buffer", c.c_void_p)]


class ObjectAttributes(c.Structure):
    _fields_ = [
        ("length", w.ULONG), ("root", w.HANDLE), ("name", c.POINTER(UnicodeString)),
        ("flags", w.ULONG), ("security", c.c_void_p), ("quality", c.c_void_p),
    ]


class IoStatus(c.Structure):
    _fields_ = [("status", c.c_void_p), ("information", c.c_size_t)]


class DirectoryEntry(c.Structure):
    _fields_ = [
        ("next_offset", w.DWORD), ("index", w.DWORD), ("times_and_sizes", c.c_int64 * 6),
        ("attributes", w.DWORD), ("name_bytes", w.DWORD), ("ea_size", w.DWORD),
        ("short_name_length", c.c_byte), ("short_name", w.WCHAR * 12),
        ("file_id", c.c_int64), ("name", w.WCHAR * 1),
    ]


def bind(library, name, result, *args):
    function = getattr(library, name)
    function.restype = result
    function.argtypes = args
    return function


create_file = bind(
    kernel, "CreateFileW", w.HANDLE, w.LPCWSTR, w.DWORD, w.DWORD,
    c.c_void_p, w.DWORD, w.DWORD, w.HANDLE,
)
close_handle = bind(kernel, "CloseHandle", w.BOOL, w.HANDLE)
file_info = bind(kernel, "GetFileInformationByHandle", w.BOOL, w.HANDLE, c.POINTER(FileInfo))
info_ex = bind(kernel, "GetFileInformationByHandleEx", w.BOOL, w.HANDLE, c.c_int, c.c_void_p, w.DWORD)
set_info = bind(kernel, "SetFileInformationByHandle", w.BOOL, w.HANDLE, c.c_int, c.c_void_p, w.DWORD)
drive_type = bind(kernel, "GetDriveTypeW", w.UINT, w.LPCWSTR)
volume_info = bind(
    kernel, "GetVolumeInformationW", w.BOOL, w.LPCWSTR, w.LPWSTR, w.DWORD,
    c.c_void_p, c.c_void_p, c.c_void_p, w.LPWSTR, w.DWORD,
)
nt_create = bind(
    ntdll, "NtCreateFile", w.LONG, c.POINTER(w.HANDLE), w.DWORD,
    c.POINTER(ObjectAttributes), c.POINTER(IoStatus), c.c_void_p,
    w.DWORD, w.DWORD, w.DWORD, w.DWORD, c.c_void_p, w.DWORD,
)
nt_query = bind(
    ntdll, "NtQueryInformationFile", w.LONG, w.HANDLE, c.POINTER(IoStatus),
    c.c_void_p, w.DWORD, c.c_int,
)
nt_error = bind(ntdll, "RtlNtStatusToDosError", w.ULONG, w.LONG)
known_folder = bind(
    shell, "SHGetKnownFolderPath", w.LONG, c.c_void_p, w.DWORD, w.HANDLE, c.POINTER(c.c_void_p)
)
free = bind(ole, "CoTaskMemFree", None, c.c_void_p)
user_packages = bind(
    kernel, "GetPackagesByPackageFamily", w.LONG, w.LPCWSTR, c.POINTER(w.UINT),
    c.c_void_p, c.POINTER(w.UINT), c.c_void_p,
)
process_snapshot = bind(kernel, "CreateToolhelp32Snapshot", w.HANDLE, w.DWORD, w.DWORD)
first_process = bind(kernel, "Process32FirstW", w.BOOL, w.HANDLE, c.POINTER(ProcessEntry))
next_process = bind(kernel, "Process32NextW", w.BOOL, w.HANDLE, c.POINTER(ProcessEntry))
open_process = bind(kernel, "OpenProcess", w.HANDLE, w.DWORD, w.BOOL, w.DWORD)
process_package = bind(
    kernel, "GetPackageFamilyName", w.LONG, w.HANDLE, c.POINTER(w.UINT), w.LPWSTR,
)


def folder_path(identifier):
    folder_id = (c.c_char * 16).from_buffer_copy(UUID(identifier).bytes_le)
    value = c.c_void_p()
    result = known_folder(folder_id, 0, None, c.byref(value))
    if result:
        raise Unsafe(f"无法读取 Windows 已知目录（HRESULT {result & 0xffffffff:#x}）")
    try:
        return Path(c.wstring_at(value))
    finally:
        free(value)


def local_appdata():
    return folder_path("f1b32785-6fba-4fcf-9d55-7b8e7f157091")


def check_name(name):
    if (
        not name or name in {".", ".."} or "/" in name or "\\" in name
        or ":" in name or os.path.isreserved(name)
        or len(name.encode("utf-16-le")) > 510
    ):
        raise Unsafe(f"不支持的 Windows 文件名 {name!r}")
    name.encode("utf-8")
    return name


def extended(path):
    if not path.is_absolute() or len(path.drive) != 2 or path.drive[1] != ":":
        raise Unsafe(f"只支持本机绝对路径 {path}")
    return "\\\\?\\" + str(path)


def check_volume(path):
    filesystem = c.create_unicode_buffer(32)
    if drive_type(path.anchor) != 3:
        raise Unsafe(f"只支持本机固定磁盘 {path.anchor}")
    if not volume_info(path.anchor, None, 0, None, None, None, filesystem, len(filesystem)):
        raise c.WinError(c.get_last_error())
    if filesystem.value != "NTFS":
        raise Unsafe(f"只支持 NTFS 卷 {path.anchor}")


def open_root(path, access, share):
    flags = 0x02000000 | 0x00200000  # BACKUP_SEMANTICS | OPEN_REPARSE_POINT
    handle = create_file(extended(path), access, share, None, OPEN_EXISTING, flags, None)
    if handle == INVALID_HANDLE:
        error = c.get_last_error()
        raise c.WinError(error, f"{c.FormatError(error).strip()} ({path})")
    return handle


def open_child(parent, path, access, share, *, directory=False, disposition=1):
    # A single component is resolved relative to a directory handle. No ancestor
    # is looked up by name again, even if its path changes or becomes a junction.
    name = check_name(path.name)
    encoded = name.encode("utf-16-le")
    raw_name = c.create_string_buffer(encoded + b"\0\0")
    string = UnicodeString(len(encoded), len(encoded) + 2, c.addressof(raw_name))
    attrs = ObjectAttributes(c.sizeof(ObjectAttributes), parent, c.pointer(string), 0x1040)
    options = 0x00200020 | (0x1 if directory else 0x40)
    handle = w.HANDLE()
    ios = IoStatus()
    status = nt_create(
        c.byref(handle), access | SYNCHRONIZE, c.byref(attrs), c.byref(ios),
        None, 0, share, disposition, options, None, 0,
    )
    if status < 0:
        error = nt_error(status)
        raise c.WinError(error, f"{c.FormatError(error).strip()} ({path})")
    return handle.value


def metadata(handle, path, directory):
    info = FileInfo()
    if not file_info(handle, c.byref(info)):
        raise c.WinError(c.get_last_error())
    if bool(info.attributes & DIRECTORY) != directory or info.attributes & UNSAFE_ATTRIBUTES:
        raise Unsafe(f"路径类型不符，或包含重解析点、离线或加密数据 {path}")
    return info


@contextmanager
def pin_directory(parent, path, disposition=1):
    # Denying delete-sharing pins this directory and prevents its name being replaced.
    access = LIST_DIRECTORY | READ_ATTRIBUTES
    share = SHARE_READ | SHARE_WRITE
    if parent is None:
        handle = open_root(path, access, share)
    else:
        handle = open_child(parent, path, access, share, directory=True, disposition=disposition)
    try:
        info = metadata(handle, path, directory=True)
        yield handle, (info.volume, info.index_high, info.index_low)
    finally:
        close_handle(handle)


def pin_path(stack, path):
    extended(path)
    check_volume(path)
    handle = None
    for ancestor in (*reversed(path.parents), path):
        handle, _ = stack.enter_context(pin_directory(handle, ancestor))
    return handle


def directory_entries(handle):
    buffer = c.create_string_buffer(64 * 1024)
    kind = 11  # FileIdBothDirectoryRestartInfo
    while info_ex(handle, kind, buffer, len(buffer)):
        offset = 0
        while True:
            entry = DirectoryEntry.from_buffer(buffer, offset)
            start = offset + DirectoryEntry.name.offset
            name = buffer[start:start + entry.name_bytes].decode("utf-16-le")
            if name not in {".", ".."}:
                yield check_name(name), entry.attributes
            if not entry.next_offset:
                break
            offset += entry.next_offset
        kind = 10  # FileIdBothDirectoryInfo
    if c.get_last_error() not in {2, 18}:
        raise c.WinError(c.get_last_error())


def file_stamp(handle, path, for_delete=False):
    info = metadata(handle, path, directory=False)
    if info.links != 1:
        raise Unsafe(f"存在共享硬链接 {path}")
    if for_delete and info.attributes & 1:
        raise Unsafe(f"存在只读文件 {path}")
    basic = BasicInfo()
    if not info_ex(handle, 0, c.byref(basic), c.sizeof(basic)):
        raise c.WinError(c.get_last_error())
    return (
        info.volume, info.index_high, info.index_low,
        (info.size_high << 32) | info.size_low, basic.created, basic.written,
        basic.changed, basic.attributes,
    )


def check_streams(handle, path):
    # A bounded query fails closed on unexpected streams, including oversize listings.
    buffer = c.create_string_buffer(1024)
    if not info_ex(handle, 7, buffer, len(buffer)):  # FileStreamInfo
        raise c.WinError(c.get_last_error())
    stream = FileStreamInfo.from_buffer(buffer)
    offset = FileStreamInfo.name.offset
    name = buffer[offset:offset + stream.name_bytes]
    if stream.next_offset or name != "::$DATA".encode("utf-16-le"):
        raise Unsafe(f"存在备用数据流 {path}")
    ea_size = w.ULONG()
    status = nt_query(handle, c.byref(IoStatus()), c.byref(ea_size), c.sizeof(ea_size), 7)
    if status < 0:
        raise c.WinError(nt_error(status))
    if ea_size.value:
        raise Unsafe(f"存在 NTFS 扩展属性 {path}")


@contextmanager
def open_file(parent, path, *, delete=False, create=False, source=False):
    access = READ | (DELETE if delete else 0) | (WRITE if create else 0)
    share = 0 if create else SHARE_READ
    handle = open_child(parent, path, access, share, disposition=2 if create else 1)
    try:
        if source:
            stamp = file_stamp(handle, path, for_delete=True)
            check_streams(handle, path)
        else:
            stamp = file_stamp(handle, path)
        flags = os.O_BINARY | (os.O_RDWR if create else os.O_RDONLY)
        fd = msvcrt.open_osfhandle(handle, flags)
    except BaseException:
        close_handle(handle)
        raise
    try:
        file = os.fdopen(fd, "w+b" if create else "rb")
    except BaseException:
        os.close(fd)
        raise
    with file:
        yield file, handle, stamp


def mark_delete(handle, path):
    delete = c.c_ubyte(1)
    if not set_info(handle, 4, c.byref(delete), c.sizeof(delete)):  # FileDispositionInfo
        error = c.get_last_error()
        raise c.WinError(error, f"{c.FormatError(error).strip()} ({path})")


def package_registered(family):
    count = w.UINT()
    length = w.UINT()
    result = user_packages(family, c.byref(count), None, c.byref(length), None)
    if result == 122 or (result == 0 and count.value):
        return True
    if result == 0:
        return False
    raise c.WinError(result)


def process_enumeration_error():
    error = c.WinError(c.get_last_error())
    return Unsafe(f"无法核对 Windows 进程状态，已停止操作。{error}")


def product_running(family, names):
    snapshot = process_snapshot(2, 0)  # TH32CS_SNAPPROCESS
    if snapshot == INVALID_HANDLE:
        raise process_enumeration_error()
    try:
        process = ProcessEntry()
        process.size = c.sizeof(process)
        ok = first_process(snapshot, c.byref(process))
        if not ok:
            raise process_enumeration_error()
        while ok:
            if process.name.casefold() in names:
                return True
            handle = open_process(0x1000, False, process.pid)  # limited query access
            if handle:
                try:
                    name = c.create_unicode_buffer(128)
                    length = w.UINT(len(name))
                    result = process_package(handle, c.byref(length), name)
                    if result == 0 and name.value.casefold() == family.casefold():
                        return True
                finally:
                    close_handle(handle)
            ok = next_process(snapshot, c.byref(process))
        if c.get_last_error() != 18:  # ERROR_NO_MORE_FILES
            raise process_enumeration_error()
        return False
    finally:
        close_handle(snapshot)
