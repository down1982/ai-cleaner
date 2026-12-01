import re
from dataclasses import dataclass

from . import windows


@dataclass(frozen=True)
class Product:
    key: str
    label: str
    family: str
    executables: frozenset[str]


PRODUCTS = {
    product.key: product
    for product in (
        Product("codex", "OpenAI Codex（MSIX）", "OpenAI.Codex_2p2nqsd0c76g0",
                frozenset({"chatgpt.exe", "codex.exe", "codex-app.exe"})),
        Product("claude", "Claude Desktop（MSIX）", "Claude_pzs8sxrjxfjjc",
                frozenset({"claude.exe", "claude-desktop.exe", "claudecoworkservice.exe",
                           "claude-cowork-service.exe"})),
    )
}

# These are per-package state locations. Other parts of the package and profile
# are deliberately outside the cleanup scope.
STATE_DIRECTORIES = frozenset({"LocalState", "LocalCache", "RoamingState", "Settings"})
FAMILY = re.compile(r"[A-Za-z0-9][A-Za-z0-9.-]{2,49}_[a-z0-9]{13}", re.ASCII)


def package_product(family):
    if not FAMILY.fullmatch(family):
        raise windows.Unsafe("无效的 Windows 软件包系列标识")
    for product in PRODUCTS.values():
        if product.family.casefold() == family.casefold():
            return product
    return Product("msix", family, family, frozenset())


def blocked_reason(product):
    if windows.package_registered(product.family):
        return "当前用户仍注册了此软件包"
    if windows.product_running(product.family, product.executables):
        return "检测到软件包进程或同名进程仍在运行"
    return None
