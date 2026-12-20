"""Rehearse recovery with authenticated release downloads in a disposable hosted account."""

from contextlib import nullcontext
import json
import os
from pathlib import Path
import platform
import re
import secrets
import shutil
import subprocess
import sys
import tempfile
import traceback
from zipfile import ZipFile

import release_provenance as proof
from release_candidate import DESKTOP, check_architecture, digest, executable_name
from release_tag import VERSION_TAG
from recovery_terminal import prompted

FIXTURE = Path(__file__).resolve().parents[1] / "testdata/identity/recovery-v1.json"
OWNER = json.loads(FIXTURE.read_bytes())
# Public BIP39 fixtures, also used in review_terminal.py. Never accept user words.
COMPANY = b"zoo " * 23 + b"vote"
PAPER = b"24 English recovery words: "
CONFIRM = (b"Type yes to enroll a replacement: ", b"yes")
APPROVE = (b"Type yes to proceed: ", b"yes")


def packages(folder, assets, tag, sha, target):
    def verified(name):
        matches = [a for a in assets if a["name"] == name]
        if len(matches) != 1:
            raise ValueError("Missing or duplicate release asset")
        proof.download(folder, matches[0])
        path = folder / name
        subprocess.run(proof.command(path, tag, sha, proof.WORKFLOW), check=True, timeout=90,
                       capture_output=True)
        return path

    manifest = json.loads(verified(proof.MANIFEST).read_bytes())
    number = manifest["build"]
    hashes = manifest["assets"]
    if (not re.fullmatch(r"[0-9]+\.[0-9]+", number)
            or manifest != proof.manifest_data(tag, sha, number, hashes)):
        raise ValueError("Unexpected release manifest")
    binaries, evidence = [], {}
    for client, name in zip(("mooseoft", DESKTOP), proof.names(tag, number, target)[1:4:2]):
        archive = verified(name)
        if digest(archive) != hashes.get(name):
            raise ValueError("Package differs from attested manifest")
        member = executable_name(client, target)
        binary = folder / Path(member).name
        with ZipFile(archive) as package:
            if package.namelist().count(member) != 1 or package.getinfo(member).file_size > 268435456:
                raise ValueError("Unexpected executable in package")
            with package.open(member) as source, binary.open("xb") as out:
                shutil.copyfileobj(source, out)
        with binary.open("rb") as stream:
            check_architecture(stream, target)
        binary.chmod(0o700)
        binaries.append(binary)
        evidence[name] = hashes[name]
    return binaries, evidence


def contents(path):
    if path.is_file():
        return digest(path)
    if not path.is_dir():
        raise ValueError("Missing recovered collection")
    return {entry.relative_to(path).as_posix(): None if entry.is_dir() else digest(entry)
            for entry in path.rglob("*")}


CATEGORIES = (
    b"vault passphrases differ", b"passphrase is required", b"profile directory",
    b"Access is denied", b"device conflict", b"operation canceled", b"stack overflow",
    b"profile ACL", b"profile owner", b"invalid component", b"open state file",
    b"private Windows permissions", b"invalid input", b"credential", b"terminal",
)


def check_result(status, output, expected, errors=b""):
    if status != expected or (expected and output):
        # Classify known errors without exposing any command, path or response.
        for marker in CATEGORIES:
            if marker in errors:
                print(f"drill-category {marker.decode()}", flush=True)
                break
        system = re.search(rb"\(os error ([0-9]{1,8})\)", errors)
        if system:
            print("drill-os " + system[1].decode(), flush=True)
        print(f"drill-status {status}", flush=True)
        raise RuntimeError("Unexpected exit status or output on failure")


def run(cli, *args, replies=(), expected=0):
    command = [*cli, *args]
    if replies:
        status, output, errors = prompted(command, replies)
    else:
        result = subprocess.run(command, stdin=subprocess.DEVNULL, capture_output=True, timeout=30)
        status, output, errors = result.returncode, result.stdout, result.stderr
    check_result(status, output, expected, errors)
    return output


def require(condition):
    if not condition:
        raise RuntimeError("Packaged recovery check failed")


def enroll(cli, name, words, password, *args, interrupt=False):
    replies = [(PAPER, words), CONFIRM]
    if password:
        args = (*args, "--vault")
        replies.extend([(b"Choose a vault passphrase: ", password),
                        (b"Repeat the vault passphrase: ", password)])
    command = [*cli, "identity", "recover", "--name", name, *args]
    if interrupt:
        status, output, _ = prompted(command, [*replies, (APPROVE[0], None)])
        require(status != 0 and b"Device code" in output)
    else:
        run(command, replies=replies)


def device(cli):
    return re.search(rb"(?m)^Device code  ([0-9a-f]{64})\r?$", run(cli, "identity", "show"))[1].decode()


def check_copy(expected, destination):
    require(contents(destination) == expected)


def create_archives(cli, desktop, folder, password):
    owner = [cli, "--home", folder / "employee"]
    company = [cli, "--home", folder / "custodian"]
    enroll(owner, "Employee", OWNER["mnemonic"].encode(), password)
    enroll(company, "Custodian", COMPANY, password)
    unlock = [(b"Vault passphrase: ", password)] if password else []
    card = folder / "company.contact"
    policy = folder / "company.policy"
    run(company, "contact", "export", "--out", card, replies=unlock)
    run(company, "policy", "issue", "--revision", "1", "--out", policy, replies=[(PAPER, COMPANY)])
    run(owner, "contact", "import", card)
    run(owner, "contact", "verify", "Custodian", "--device-code", device(company))
    authority = run(company, "identity", "list").split()[0].decode()
    run(owner, "policy", "install", policy, "--authority", authority, "--review", replies=[APPROVE])
    original = folder / "note.bin"
    original.write_bytes(bytes(range(256)) * 17)
    project = folder / "Project"
    (project / "empty").mkdir(parents=True)
    (project / "nested").mkdir()
    shutil.copyfile(original, project / "nested/note.bin")
    (project / "blank").touch()
    expected = {}
    for source in (original, project):
        archive = folder / (source.name + ".moose")
        run(owner, "encrypt", source, "--out", archive, replies=unlock)
        expected[archive.name] = contents(source)
        if not password and (sys.platform == "linux" or (sys.platform == "win32" and source.is_file())):
            from recovery_desktop import encrypt
            other = folder / ("desktop-" + archive.name)
            encrypt(desktop, folder / "employee", source, other)
            expected[other.name] = contents(source)
    return expected, device(owner)


def recover(cli, desktop, folder, transfer, password):
    expected, old_device = json.loads((transfer / "checks.json").read_bytes())
    paper = (PAPER, OWNER["mnemonic"].encode())
    clean = [cli, "--home", folder / "clean"]
    for name, reference in expected.items():
        archive = transfer / name
        option = "--out-dir" if isinstance(reference, dict) else "--out"
        for recipient, words in (("employee", paper), ("company", (PAPER, COMPANY))):
            dest = folder / (recipient + "-" + name)
            run(clean, "decrypt", archive, "--recovery", "--review", option, dest,
                replies=[words, APPROVE])
            check_copy(reference, dest)
        if sys.platform == "linux" and not password and not name.startswith("desktop-"):
            from recovery_desktop import decrypt
            dest = folder / ("gui-" + name)
            decrypt(desktop, folder / "empty", archive, dest, paper[1])
            check_copy(reference, dest)

    source = transfer / "note.bin.moose"
    args = ["decrypt", source, "--recovery", "--review", "--out"]
    run(clean, *args, "-", replies=[paper, (APPROVE[0], b"no")], expected=1)
    denied = folder / "denied"
    run(clean, *args, denied, replies=[paper, (APPROVE[0], b"no")], expected=1)
    require(not denied.exists())
    damaged = folder / "damaged.moose"
    damaged.write_bytes(source.read_bytes()[:-1])
    run(clean, "decrypt", damaged, "--recovery", "--review", "--out", "-", replies=[paper], expected=1)
    existing = folder / "existing"
    existing.write_bytes(os.urandom(64))
    before = digest(existing)
    run(clean, *args, existing, expected=1)
    require(digest(existing) == before)

    # Kill the real process after enrollment at sender review. Retry just the
    # archive step using the already installed replacement device.
    restored = [cli, "--home", folder / "replacement"]
    copy = folder / "daily.moose"
    enroll(restored, "Employee", paper[1], password, "--file", source, "--review",
           "--out", copy, interrupt=True)
    current = device(restored)
    require(current != old_device and not copy.exists())
    require(run(restored, "identity", "list").split()[0].decode() == OWNER["fingerprint"])
    unlock = [(b"Vault passphrase: ", password)] if password else []
    run(restored, "decrypt", source, "--out", "-", replies=unlock, expected=3)
    run(restored, "decrypt", source, "--recovery", "--archive", "--review", "--out", copy,
        replies=[paper, *unlock, APPROVE])
    daily = folder / "daily.bin"
    run(restored, "decrypt", copy, "--review", "--out", daily, replies=[*unlock, APPROVE])
    check_copy(expected[source.name], daily)
    require(device(restored) == current)
    # The historical signature must not silently resolve a signing conflict.
    fresh = folder / "new.moose"
    run(restored, "encrypt", daily, "--out", fresh, replies=unlock, expected=1)
    require(not fresh.exists())
    run(restored, "contact", "verify", OWNER["fingerprint"], "--device-code", current)
    run(restored, "encrypt", daily, "--out", fresh, replies=unlock)
    require(fresh.is_file())


def prepare_windows_folder(folder):
    # CPython 3.13+ gives a 0700 directory an OWNER RIGHTS ACE. The profile
    # checker requires an explicit trusted SID even on ancestor directories.
    # Restrict only this newly allocated, empty scratch directory to its user.
    if any(folder.iterdir()):
        raise ValueError("Expected an empty rehearsal directory")
    # Cold PowerShell startup on the hosted ARM64 image can exceed 30 seconds.
    subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", """
        $ErrorActionPreference = 'Stop'
        $acl = [System.Security.AccessControl.DirectorySecurity]::new()
        $acl.SetAccessRuleProtection($true, $false)
        $user = [System.Security.Principal.WindowsIdentity]::GetCurrent().User
        $acl.AddAccessRule([System.Security.AccessControl.FileSystemAccessRule]::new(
            $user, 'FullControl', 'ContainerInherit, ObjectInherit', 'None', 'Allow'))
        Set-Acl -LiteralPath $env:DRILL_PATH -AclObject $acl
    """], env=dict(os.environ, DRILL_PATH=str(folder)), check=True, capture_output=True, timeout=90)


def phase(action, backend, cli, desktop, transfer):
    from native_recovery import temporary_keychain

    with tempfile.TemporaryDirectory() as work:
        folder = Path(work)
        if sys.platform == "win32":
            prepare_windows_folder(folder)
        store = (temporary_keychain(folder) if backend == "native" and sys.platform == "darwin"
                 else nullcontext())
        password = secrets.token_hex(24).encode() if backend == "vault" else None
        chooser = nullcontext()
        if backend == "native" and sys.platform == "linux":
            from recovery_desktop import file_chooser
            chooser = file_chooser(folder)
        with store, chooser:
            if action == "create":
                expected, device_code = create_archives(cli, desktop, folder, password)
                for name in expected:
                    shutil.copyfile(folder / name, transfer / name)
                (transfer / "checks.json").write_text(json.dumps([expected, device_code]))
            elif action == "recover":
                recover(cli, desktop, folder, transfer, password)
            else:
                raise ValueError("Invalid phase")


def rehearse(cli, desktop, backend):
    # Completely tear down the first home and credential store before recovery.
    with tempfile.TemporaryDirectory() as transfer:
        for action in ("create", "recover"):
            print(f"Running {backend} {action}", flush=True)
            with tempfile.TemporaryDirectory() as home:
                command = [sys.executable, "-B", __file__, action, backend, cli, desktop, transfer]
                env = dict(os.environ)
                for key in ("MOOSEOFT_HOME", "MOOSEOFT_IDENTITY", "GH_TOKEN", "GITHUB_TOKEN",
                            "GITHUB_STEP_SUMMARY", "GITHUB_ENV", "GITHUB_OUTPUT"):
                    env.pop(key, None)
                if sys.platform == "linux":
                    for key in ("WAYLAND_DISPLAY", "XDG_DATA_HOME", "XDG_CONFIG_HOME",
                                "XDG_CACHE_HOME", "DBUS_SESSION_BUS_ADDRESS", "GNOME_KEYRING_CONTROL"):
                        env.pop(key, None)
                    env.update(HOME=home, XDG_RUNTIME_DIR=home, XDG_CURRENT_DESKTOP="GNOME",
                               LC_ALL="C.UTF-8")
                    if backend == "native":
                        command = ["xvfb-run", "-a", "dbus-run-session", "--", "bash", "-ec", """
                            openssl rand -hex 32 | gnome-keyring-daemon --unlock --components=secrets
                            gnome-keyring-daemon --start --components=secrets
                            exec "$@"
                        """, "recovery", *command]
                result = subprocess.run(command, env=env, stdin=subprocess.DEVNULL,
                                        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=240)
                if result.returncode:
                    # Only forward allowlisted failure details from the worker.
                    for status in re.findall(rb"^drill-status (-?[0-9]{1,10})\r?$", result.stdout, re.M):
                        print("Unexpected CLI exit status " + status.decode(), flush=True)
                    for code in re.findall(rb"^drill-os ([0-9]{1,8})\r?$", result.stdout, re.M):
                        print("CLI operating system error " + code.decode(), flush=True)
                    for category in CATEGORIES:
                        if b"drill-category " + category in result.stdout.splitlines():
                            print("CLI failure category " + category.decode(), flush=True)
                    for marker in re.findall(rb"drill-failure ([0-9,]{1,60})\r?$", result.stdout, re.M):
                        print("Worker error code and source lines " + marker.decode(), flush=True)
                    raise RuntimeError("Recovery phase failed")


def main():
    if os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted":
        raise RuntimeError("Requires a disposable hosted account")
    if sys.platform == "win32":
        # Use the disposable account's local application data volume. A runner
        # can place its shared temporary directory under a writable ancestor.
        tempfile.tempdir = str(Path(os.environ["LOCALAPPDATA"]).resolve(strict=True))
    if len(sys.argv) > 1:
        phase(*sys.argv[1:3], *map(Path, sys.argv[3:]))
        return
    tag = os.environ["RELEASE_TAG"]
    sha = os.environ["RELEASE_SHA"]
    if not VERSION_TAG.fullmatch(tag) or not re.fullmatch("[0-9a-f]{40}", sha):
        raise ValueError("Invalid release identity")
    cpu = {"ARM64": "aarch64", "X64": "x86_64"}[os.environ["RUNNER_ARCH"]]
    [target] = [t for t, (host, _) in proof.TARGETS.items()
                if host == sys.platform and t.startswith(cpu + "-")]
    api = f"repos/{proof.REPO}/releases/tags/{tag}"
    release = json.loads(subprocess.check_output(["gh", "api", api], timeout=60))
    require(release["tag_name"] == tag and not release["draft"])
    with tempfile.TemporaryDirectory() as folder:
        print(f"Verifying {tag} {target} downloads", flush=True)
        (cli, desktop), hashes = packages(Path(folder), release["assets"], tag, sha, target)
        os.environ.pop("GH_TOKEN", None)
        print("Checking packaged Desktop", flush=True)
        subprocess.run([desktop, "--version"], check=True, capture_output=True, timeout=30)
        for backend in ("vault", "native"):
            rehearse(cli, desktop, backend)
    store = {"linux": "Secret Service", "darwin": "Keychain", "win32": "DPAPI"}[sys.platform]
    lines = [f"Passed on {platform.system()} {platform.release()} {target} at {tag} ({sha})",
             f"Portable vault and {store} recovery passed"]
    if sys.platform == "linux":
        lines.append("Desktop and CLI exchanged files and collections in both directions")
    elif sys.platform == "win32":
        lines.append("The CLI recovered a Desktop file with employee and company paper")
    else:
        lines.append("Desktop version check only. CLI exercised both stores.")
    lines.extend(f"{sha256}  {name}" for name, sha256 in hashes.items())
    print("\n".join(lines))
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
        print("\n\n".join(lines), file=summary)


def safe_main():
    try:
        main()
    except Exception as error:
        # Report locations in this harness without serializing exception text,
        # subprocess arguments, tracebacks, or the user's filesystem paths.
        if len(sys.argv) > 1:
            lines = [str(frame.lineno) for frame in traceback.extract_tb(error.__traceback__)
                     if Path(frame.filename).name in ("packaged_recovery.py", "recovery_terminal.py",
                                                      "recovery_desktop.py", "native_recovery.py")]
            # The first number is an OS error code when available.
            code = getattr(error, "winerror", None) or getattr(error, "errno", None) or 0
            print("drill-failure " + ",".join([str(code), *lines]), flush=True)
        sys.exit("Packaged recovery or cleanup failed. Diagnostics withheld.")


if __name__ == "__main__":
    safe_main()
