"""Private controlling terminals for disposable release drills. Never log replies or output."""

from contextlib import contextmanager
import os
import subprocess
import sys
import tempfile
import time


@contextmanager
def unix_prompt(command, output, errors):
    import pty
    from review_terminal import claim_terminal, read_terminal

    master, slave = pty.openpty()
    with os.fdopen(master, "r+b", buffering=0) as terminal, os.fdopen(slave, "rb") as tty:
        with subprocess.Popen(command, stdin=tty, stdout=output, stderr=errors,
                              preexec_fn=claim_terminal) as child:
            tty.close()
            try:
                yield child, lambda prompt: read_terminal(terminal, prompt), terminal.write, lambda: read_terminal(terminal)
            finally:
                if child.poll() is None:
                    child.kill()


@contextmanager
def windows_prompt(command, output, errors):
    import ctypes as c
    from ctypes import wintypes as w

    # The worker is disposable. Attach only to the hidden console we create for
    # this command. stdin/stdout redirection does not carry approvals or words.
    kernel = c.WinDLL("kernel32", use_last_error=True)
    startup = subprocess.STARTUPINFO()
    startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
    startup.wShowWindow = subprocess.SW_HIDE
    kernel.FreeConsole()
    with subprocess.Popen(command, creationflags=subprocess.CREATE_NEW_CONSOLE, startupinfo=startup,
                          stdin=subprocess.DEVNULL, stdout=output, stderr=errors) as child:
        try:
            deadline = time.monotonic() + 10
            while not kernel.AttachConsole(child.pid):
                if child.poll() is not None or time.monotonic() >= deadline:
                    raise c.WinError(c.get_last_error())
                time.sleep(0.05)

            @contextmanager
            def handle(name):
                kernel.CreateFileW.argtypes = [w.LPCWSTR, w.DWORD, w.DWORD, c.c_void_p,
                                               w.DWORD, w.DWORD, w.HANDLE]
                kernel.CreateFileW.restype = w.HANDLE
                # GENERIC_READ | GENERIC_WRITE, shared read/write, OPEN_EXISTING.
                h = w.HANDLE(kernel.CreateFileW(name, 0xC0000000, 3, None, 3, 0, None))
                if h.value == w.HANDLE(-1).value:
                    raise c.WinError(c.get_last_error())
                try:
                    yield h
                finally:
                    kernel.CloseHandle(h)

            with handle("CONIN$") as input_handle, handle("CONOUT$") as output_handle:
                count = w.DWORD()

                def wait(prompt):
                    text = c.create_unicode_buffer(16384)
                    deadline = time.monotonic() + 20
                    while child.poll() is None and time.monotonic() < deadline:
                        if not kernel.ReadConsoleOutputCharacterW(
                            output_handle, text, len(text), 0, c.byref(count)
                        ):
                            raise c.WinError(c.get_last_error())
                        if prompt.decode().strip() in text[:count.value]:
                            return
                        time.sleep(0.05)
                    raise TimeoutError("Expected console prompt did not appear")

                def send(data):
                    # KEY_EVENT input records with Unicode characters and carriage return.
                    class Key(c.Structure):
                        _fields_ = [("kind", w.WORD), ("down", w.BOOL), ("repeat", w.WORD),
                                    ("vk", w.WORD), ("scan", w.WORD), ("char", w.WCHAR),
                                    ("flags", w.DWORD)]

                    keys = (Key * len(data))(*(Key(1, True, 1, 0, 0, ch, 0)
                                               for ch in data.decode().replace("\n", "\r")))
                    if not kernel.WriteConsoleInputW(input_handle, keys, len(keys), c.byref(count)):
                        raise c.WinError(c.get_last_error())
                    if count.value != len(keys):
                        raise RuntimeError("Incomplete console input")

                yield child, wait, send, lambda: None
        finally:
            if child.poll() is None:
                child.kill()
            kernel.FreeConsole()


def prompted(command, replies):
    session = windows_prompt if sys.platform == "win32" else unix_prompt
    with tempfile.TemporaryFile() as output, tempfile.TemporaryFile() as errors:
        with session(command, output, errors) as (child, wait, send, drain):
            for prompt, answer in replies:
                wait(prompt)
                if answer is not None and output.tell():
                    raise RuntimeError("Output before approval")
                if answer is None:
                    child.kill()
                    break
                send(answer + b"\n")
            drain()
            status = child.wait(timeout=30)
        output.seek(0)
        errors.seek(0)
        return status, output.read(), errors.read(4096)
