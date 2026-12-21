"""Install a disposable public kit on a fresh GitHub-hosted machine after other tests."""
import json
import os
from pathlib import Path
import subprocess
import tempfile


def main():
    if os.getenv("RUNNER_ENVIRONMENT") != "github-hosted" or os.getenv("GITHUB_ACTIONS") != "true":
        raise RuntimeError("Run only on disposable hosted runners")
    windows = os.name == "nt"
    cli = Path("target/release/mooseoft.exe" if windows else "target/release/mooseoft").resolve()
    root = Path(os.environ["ProgramFiles"]) / "Mooseoft-Policy" if windows else Path("/etc/mooseoft")
    if os.path.lexists(root):
        raise RuntimeError("Expected an unused machine policy location")
    with tempfile.TemporaryDirectory() as work:
        kit = Path(work)
        subprocess.run(["cargo", "test", "--locked", "--release", "-p", "mooseoft-app",
                        "--lib", "--", "--ignored", "--exact", "managed_tests::prepare_runner_kit"],
                       env=dict(os.environ, MOOSEOFT_RUNNER_KIT=work), check=True)
        pins = json.loads((kit / "pins.json").read_text())
        deploy = [cli, "provision"]
        admin = deploy if windows else ["sudo", "-n", *deploy]

        def status(code):
            result = subprocess.run([*deploy, "status", "--json"], stdout=subprocess.PIPE)
            if result.returncode != code:
                raise RuntimeError(f"Unexpected readiness exit {result.returncode} (expected {code})")
            return json.loads(result.stdout)

        if status(0)["managed"]:
            raise RuntimeError("Unexpected existing installation")
        args = ["install", work, "--organization", pins["organization"],
                "--authority", pins["authority"], "--signer", pins["signer"],
                "--device", pins["device"], "--sequence", "1", "--revision", "1"]
        subprocess.run([*admin, *args], check=True)
        if status(0)["device"] != pins["device"]:
            raise RuntimeError("Employee could not read the pinned device")
        if not windows:
            if subprocess.run([*deploy, "remove"], capture_output=True).returncode == 0:
                raise RuntimeError("Employee could remove management")
            for path in (root, root / "state", root / "lock"):
                if path.stat().st_uid or os.access(path, os.W_OK):
                    raise RuntimeError("Unprotected system policy")
        subprocess.run([*admin, "update", work], check=True)
        subprocess.run([*admin, "revoke"], check=True)
        if status(6)["ready"]:
            raise RuntimeError("Revocation did not block encryption")
        subprocess.run([*admin, "remove"], check=True)
        if status(0)["managed"]:
            raise RuntimeError("Deprovisioning failed")


if __name__ == "__main__":
    main()
