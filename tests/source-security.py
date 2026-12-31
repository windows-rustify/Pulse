"""Small baseline source/dependency check; not a substitute for FFI review."""
from pathlib import Path
import re
import tomllib

root = Path(__file__).resolve().parents[1]
manifest = tomllib.loads((root / "Cargo.toml").read_text())
for section in ("dependencies", "build-dependencies", "dev-dependencies", "target"):
    assert not manifest.get(section), f"Unexpected dependency section: {section}"
lock = tomllib.loads((root / "Cargo.lock").read_text())
assert [p["name"] for p in lock["package"]] == ["pulse"], "Unexpected locked dependency"

source = "\n".join(p.read_text() for p in (root / "src").rglob("*.rs"))
for forbidden in (
    "Shell_NotifyIcon", "SetWindowsHookEx", "SetTimer", "CreateFileW",
    "RegSetValue", "WriteProcessMemory", "std::net", "std::fs", "reqwest",
    "RegisterHotKey", "SetForegroundWindow",
):
    assert forbidden not in source, f"Unexpected native capability: {forbidden}"

# Targeted obvious-secret patterns. Never print any matching secret.
patterns = (
    r"-----BEGIN (?:RSA |OPENSSH |EC )?PRIVATE KEY-----",
    r"gh[pousr]_[A-Za-z0-9]{30,}",
    r"github_pat_[A-Za-z0-9_]{30,}",
    r"AKIA[A-Z0-9]{16}",
)
for path in root.rglob("*"):
    if not path.is_file() or any(p in {".git", "target", "artifacts"} for p in path.parts):
        continue
    if path == Path(__file__).resolve():
        continue
    try:
        content = path.read_text(encoding="utf-8")
    except UnicodeDecodeError:
        continue
    assert not any(re.search(pattern, content) for pattern in patterns), (
        f"Possible secret found in {path.relative_to(root)}"
    )
print("PASS: no third-party dependencies, unexpected native capabilities, or targeted secret matches.")
