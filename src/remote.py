#!/usr/bin/env python3
"""aloud on a server: speaks and hears on the Mac of the person, through the ssh of `aloud remote`, which put this here."""
import os, re, socket, subprocess, sys, time

SKILL = ""
USE = """aloud, on a server: the voice and the microphone are on the Mac of the person.

  aloud turn [--wait SECONDS] [TEXT...]   speaks the text there, waits, and writes what is said next (0 only speaks)
  aloud speak TEXT...                     the same as `aloud turn --wait 0`
  aloud leave                             gives the place to the next agent in line
  aloud skill                             how an agent talks with the person

The person opens it, on the Mac: `aloud serve` in one terminal, and `aloud remote THIS_SERVER` in another."""
SOCKET = os.environ.get("ALOUD_SOCKET") or os.path.expanduser("~/.local/share/aloud/aloud.sock")
SHELLS = {"sh", "bash", "zsh", "dash", "fish", "env", "timeout", "perl"}
# tells the Mac that this process is not one of its own
REMOTE = 1_000_000_000


def note(text):
    print("aloud: " + text, file=sys.stderr)


def fail(text, code=1):
    note(text)
    sys.exit(code)


def agent():
    """The first process above this one that is not a shell: it stays the same between turns."""
    pid, name = os.getppid(), "?"
    while pid > 1:
        said = subprocess.run(["ps", "-o", "ppid=,comm=", "-p", str(pid)], capture_output=True, text=True).stdout.split(None, 1)
        if len(said) < 2:
            break
        name = os.path.basename(said[1].strip().lstrip("-"))
        if name not in SHELLS or int(said[0]) <= 1:
            break
        pid = int(said[0])
    return pid, name


def ask(mark, text, wait):
    closed = "no aloud to talk with: on the Mac, the person runs `aloud serve`, and `aloud remote` with the name of this server"
    link = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    try:
        link.connect(SOCKET)
    except OSError:
        fail(closed)
    pid, name = agent()
    who = re.sub(r"[\x00-\x1f\x7f]", " ", f"{name} in {os.path.basename(os.getcwd())} on {socket.gethostname()}")
    end = None if wait is None or mark else time.monotonic() + wait
    data, refused, heard = b"", None, False

    def line():
        """One line of the reply; the last one may have no end. None when the time is over."""
        nonlocal data
        while b"\n" not in data:
            if end is not None:
                left = end - time.monotonic()
                if left <= 0:
                    return None
                link.settimeout(left)
            try:
                more = link.recv(65536)
            except socket.timeout:
                return None
            except OSError:
                more = b""
            if not more:
                out, data = data, b""
                return out.decode()
            data += more
        out, data = data.split(b"\n", 1)
        return out.decode() + "\n"

    try:
        link.sendall(f"{mark}{pid + REMOTE} {who}\n{text}".encode())
        link.shutdown(socket.SHUT_WR)
    except OSError:
        fail(closed)
    while True:
        got = line()
        if got is None:
            return refused or ("", "", "")
        fate, said = got[:1], got[1:].strip()
        if fate in ("=", "/", "!"):
            return fate, said, (line() or "").strip()
        heard = heard or bool(got)
        if fate == "x":
            refused = ("x", said, "")
        elif fate == "g":
            refused = None
        elif fate != ".":
            if refused:
                return refused
            if mark == "-":
                return "=", "", ""
            fail("aloud serve closed, or another turn of this agent took the place of this one" if heard else closed)


def main(args):
    if not args or args[0] in ("-h", "--help"):
        return print(USE)
    verb, args = args[0], args[1:]
    if verb == "skill":
        return print(SKILL.rstrip())
    if verb == "leave":
        fate, said, _ = ask("-", "", None)
        return fail(f"it is {said} that talks with them") if fate == "x" else None
    if verb not in ("turn", "speak"):
        fail(f"`aloud {verb}` runs only on the Mac of the person. Here: turn, speak, leave, skill")
    wait, words = 0.0 if verb == "speak" else None, []
    while args:
        arg = args.pop(0)
        if arg == "--":
            words += args
            break
        if arg == "--wait":
            try:
                wait = float(args.pop(0))
            except (IndexError, ValueError):
                fail("--wait needs seconds")
        elif arg.startswith("-") and len(arg) > 1:
            fail(f"no option {arg}: see aloud --help")
        else:
            words.append(arg)
    fate, said, line = ask("+" if wait == 0 else "", " ".join(words), wait)
    if not fate:
        sys.exit(3)
    if fate == "x":
        fail(f"not spoken: another agent is talking with them: {said}", 4)
    if fate == "/":
        note("they spoke over you: they did not hear all of it")
    if fate == "!":
        note("not spoken: they had already said this" if said else "not spoken: they said something first; `aloud turn` gives it")
    if line:
        note(f"also wants to talk with them: {line}. Ask them; on a yes, run `aloud leave`")
    if wait != 0:
        print(said)


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except KeyboardInterrupt:
        sys.exit(130)
