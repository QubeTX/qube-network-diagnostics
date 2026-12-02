"""Exercise ND-300 through a real PTY, including a forced-PTY SSH command.

Usage: python scripts/test-technician-terminal.py path/to/nd300
       python scripts/test-technician-terminal.py ssh -tt ... host path/to/nd300

Windows uses pywinpty; pyte reconstructs cursor-addressed screen updates on all
platforms. Unix retains a standard-library fallback for local smoke testing.
"""
import os
import queue
import re
import signal
import sys
import threading
import time


class Console:
    def __init__(self, command):
        env = dict(os.environ, TERM="xterm-256color")
        self.screen = None
        self.stream = None
        self.alternate_entered = False
        self.alternate_left = False
        try:
            import pyte

            self.screen = pyte.Screen(42, 12)
            self.stream = pyte.Stream(self.screen)
        except ImportError:
            pass
        if os.name == "nt":
            from winpty import PtyProcess

            self.child = PtyProcess.spawn(command, env=env, dimensions=(12, 42))
        else:
            import pty

            self.pid, self.fd = pty.fork()
            if self.pid == 0:
                os.execvpe(command[0], command, env)
        self.resize(42, 12)
        self.output = queue.Queue()
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        controls = ""
        try:
            while True:
                if os.name == "nt":
                    chunk = self.child.read(8192)
                else:
                    chunk = os.read(self.fd, 8192).decode("utf-8", errors="replace")
                if not chunk:
                    break
                controls = (controls + chunk)[-4096:]
                self.alternate_entered |= "\x1b[?1049h" in controls
                self.alternate_left |= "\x1b[?1049l" in controls
                self.output.put(chunk)
        except (OSError, EOFError):
            pass
        finally:
            self.output.put(None)

    def resize(self, columns, rows):
        if self.screen is not None:
            self.screen.resize(lines=rows, columns=columns)
        if os.name == "nt":
            self.child.setwinsize(rows, columns)
        else:
            import fcntl
            import struct
            import termios

            fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, columns, 0, 0))

    def send(self, keys):
        if os.name == "nt":
            self.child.write(keys)
        else:
            os.write(self.fd, keys.encode())

    def expect(self, needle, seconds=20):
        deadline = time.monotonic() + seconds
        observed = ""
        while time.monotonic() < deadline:
            if self.screen is not None and needle.casefold() in "\n".join(self.screen.display).casefold():
                return
            try:
                chunk = self.output.get(timeout=max(.01, deadline - time.monotonic()))
            except queue.Empty:
                break
            if chunk is None:
                break
            observed = (observed + chunk)[-65536:]
            if self.stream is not None:
                self.stream.feed(chunk)
            # Ratatui and ConPTY emit cursor-addressed diffs: a word can be
            # separated by SGR/cursor sequences in the byte stream. Prefer the
            # reconstructed screen and retain a dependency-free Unix fallback.
            plain = re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]", "", observed)
            if self.screen is None and needle.casefold() in plain.casefold():
                return
        # Logs need only the missing UI landmark, never local network readings.
        status = self.child.exitstatus if os.name == "nt" else "unknown"
        raise AssertionError(f"Terminal did not display {needle!r} within {seconds}s (exit={status})")

    def finish(self, expected):
        codes = (expected,) if isinstance(expected, int) else expected
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline:
            if os.name == "nt":
                if not self.child.isalive():
                    assert self.child.exitstatus in codes, self.child.exitstatus
                    return
            else:
                pid, status = os.waitpid(self.pid, os.WNOHANG)
                if pid:
                    self.pid = None
                    assert os.waitstatus_to_exitcode(status) in codes, status
                    self.assert_restored()
                    return
            time.sleep(.05)
        raise AssertionError("Terminal command did not exit")

    def assert_restored(self):
        if os.name == "nt":
            return
        import termios

        normal = termios.ECHO | termios.ICANON | termios.ISIG
        assert termios.tcgetattr(self.fd)[3] & normal == normal, "PTY remained in raw mode"
        deadline = time.monotonic() + 1
        while self.alternate_entered and not self.alternate_left and time.monotonic() < deadline:
            time.sleep(.01)
        assert not self.alternate_entered or self.alternate_left, "Alternate screen was not restored"

    def close(self):
        if os.name == "nt":
            self.child.close()
        else:
            if self.pid:
                try:
                    os.kill(self.pid, signal.SIGTERM)
                    os.waitpid(self.pid, 0)
                except ProcessLookupError:
                    pass
            os.close(self.fd)


def main():
    command = sys.argv[1:]
    if not command:
        raise SystemExit("Supply a local binary or an SSH invocation ending in the binary")
    con = Console(command + ["-t", "--tui", "--fast"])
    try:
        con.expect("TECHNICIAN")
        con.send("?")
        con.expect("Help / Esc back")
        con.send("\x1b")
        # The keyboard help itself contains a Sections heading. Wait for the
        # navigation footer so Unix has consumed Esc before the next key.
        con.expect("j/k move")
        # Stay alive beyond core collection. A TUI that works only before the
        # large technician futures are polled is not a useful keyboard smoke.
        time.sleep(8)
        con.send("?")
        con.expect("Help / Esc back")
        con.send("\x1b")
        con.expect("j/k move")
        con.resize(80, 25)
        con.expect("Tab pane")
        con.send("/")
        con.expect("Enter search")
        con.send("DNS\r")
        con.expect("Search: DNS")
        con.resize(200, 60)
        con.expect("DNS")
        con.send("R")
        con.expect("raw evidence")
        con.resize(45, 80)
        con.expect("raw evidence")
        con.send("i")
        con.expect("Esc back / Guide")
        con.send("\x1b")
        con.expect("raw evidence")
        con.resize(160, 12)
        con.expect("raw evidence")
        # Wait for an actual key response at the last size as well. A resize
        # notification and a keyboard byte can arrive together on a Unix PTY.
        con.send("?")
        con.expect("Help / Esc back")
        con.send("?")
        con.expect("raw evidence")
        con.resize(161, 12)
        con.send("q")
        con.finish(130)
    finally:
        con.close()
    print("Technician PTY passed: keyboard, resize, and active-scan cancellation")

    if len(command) == 1:
        report = Console(command + ["-t", "--tui", "--fast"])
        try:
            report.resize(140, 38)
            report.expect("j/k move")
            report.send("R")
            report.expect("Select a measurement section")
            report.send("P")
            report.expect("after collection finishes")
            report.expect("p print to terminal", seconds=265)
            report.send("P")
            report.expect("Reading guides: nd300 explain")
            report.finish((0, 1, 2))
        finally:
            report.close()
        print("Technician PTY passed: uppercase shortcuts, terminal export and normal exit")

    settings = Console(command + ["config"])
    try:
        settings.expect("ND-300 settings")
        settings.send("\r")
        settings.expect("Current")
        settings.send("\x1b")
        settings.expect("ND-300 settings")
        settings.send("q")
        settings.finish(0)
    finally:
        settings.close()
    print("Settings PTY passed: keyboard, chooser, and return without saving")

    if os.name != "nt" and len(command) == 1:
        for arguments, landmark in [(["-t", "--tui", "--fast"], "TECHNICIAN"), (["config"], "ND-300 settings")]:
            for termination in [signal.SIGTERM, signal.SIGHUP]:
                con = Console(command + arguments)
                try:
                    con.expect(landmark)
                    os.kill(con.pid, termination)
                    con.finish(130)
                finally:
                    con.close()
        print("Unix PTY passed: SIGTERM/SIGHUP restored raw mode and alternate screen")


if __name__ == "__main__":
    main()
