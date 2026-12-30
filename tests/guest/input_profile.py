"""Test-only decision model for the guest v1 input tables. No device or export APIs."""
import json

from read_vectors import ROOT, MAX_FILE, Refusal, check_basename, parse_text

PROFILE = json.loads((ROOT / "testdata/guest/inputs-v1.json").read_bytes())
LIMITS = PROFILE["scan"]
PREFIXES = tuple(bytes.fromhex(value) for value in PROFILE["blocked_prefix_hex"])


def admit_frame(width, height, size, *, offset=0, decoder=0, buffers=None):
    if not all(type(side) is int and 0 < side <= LIMITS["max_side"] for side in (width, height)):
        return False
    pixels = width * height
    if buffers is None:
        buffers = size
    return (pixels <= LIMITS["max_pixels"] and offset == 0
            and size == pixels * 4 <= LIMITS["max_rgba_bytes"]
            and 0 <= decoder <= LIMITS["max_decoder_bytes"]
            and size <= buffers <= LIMITS["max_other_buffer_bytes"])


class Scan:
    """One scan. Times are monotonic milliseconds since the user's request."""
    def __init__(self):
        self.started = None
        self.count = 0
        self.frame = None
        self.active = True

    def cancel(self):
        self.frame = None
        self.active = False
        return "stop"

    def expired(self, now):
        return (now >= LIMITS["session_timeout_ms"]
                or self.frame is not None and now - self.started >= LIMITS["frame_timeout_ms"])

    def start(self, now):
        if self.expired(now):
            self.cancel()
        if not self.active or self.frame is not None or self.count >= LIMITS["max_frames"]:
            return None
        if self.started is not None and now - self.started < LIMITS["interval_ms"]:
            return None
        self.count += 1
        self.started, self.frame = now, object()
        return self.frame

    def result(self, frame, now, symbols, *, structured=False, error=False):
        if frame is None or frame is not self.frame:
            return "stale"
        if self.expired(now) or structured or error:
            return self.cancel()
        self.frame = None
        if not symbols and self.count < LIMITS["max_frames"]:
            return "next"
        self.cancel()
        if len(symbols) != 1 or len(symbols[0]) != LIMITS["payload_bytes"]:
            return "stop"
        try:
            parse_text(symbols[0], qr=True)
        except Refusal:
            return "stop"
        return "verify"


def check_handle(platform, *, regular=True, mode=None, attributes=None, unnamed=True,
                 lengths=(0, 0, 0)):
    initial, signed, current = lengths
    if not regular or not 0 <= initial == signed == current <= MAX_FILE:
        return False
    if platform in ("macos", "linux"):
        return mode is not None and mode & 0o111 == 0
    return platform == "windows" and unnamed and attributes is not None and attributes & 0x400 == 0


def allowed_name(name):
    try:
        check_basename(name)
    except Refusal:
        return False
    _, dot, suffix = name.rpartition(".")
    return not dot or not suffix.isascii() or suffix.lower() not in PROFILE["blocked_suffixes"]


def check_file(signed, stream, source=None):
    if not allowed_name(signed):
        return "portable"
    prefix = b""
    while len(prefix) < 5:
        chunk = stream.read(5 - len(prefix))
        if not chunk:
            break
        prefix += chunk
    if prefix.startswith(PREFIXES):
        return "portable"
    if source is not None and not allowed_name(source):
        return "source"
    return "allow"
