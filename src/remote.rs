//! `aloud remote`: an agent on a server talks with the person here. ssh takes the socket of `aloud serve` there, and no
//! port is opened. A small `aloud` in Python is put there, with only what an agent needs.

use std::io::Write;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};

const CLIENT: &str = include_str!("remote.py");
const MARK: &str = "`aloud remote`, which put this here";
/// In the home folder of the server, which only its user reads.
const SOCKET: &str = ".local/share/aloud/aloud.sock";

/// The program for the server, with the skill inside.
fn client() -> String {
    let skill = serde_json::Value::from(include_str!("../skills/aloud/SKILL.md")).to_string();
    CLIENT.replacen("SKILL = \"\"", &format!("SKILL = {skill}"), 1)
}

fn ssh(host: &str) -> Command {
    let mut ssh = Command::new("ssh");
    // a connection of its own: a shared one would keep the way open after this ends
    ssh.args(["-T", "-o", "ControlPath=none", "-o", "ExitOnForwardFailure=yes"]);
    ssh.args(["-o", "ConnectTimeout=15", "-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=3"]);
    ssh.stdin(Stdio::piped()).arg(host);
    ssh
}

/// Puts the program there, and gives the home folder of the server.
fn install(host: &str) -> Result<String> {
    // sh reads it, whatever the shell of the person there is
    let script = format!(
        r#"exec sh -c 'set -eu; f="$HOME/.local/bin/aloud"
        if [ -e "$f" ] && ! grep -qF "{MARK}" "$f"; then echo "$f is another program: it stays as it is" >&2; exit 9; fi
        command -v python3 >/dev/null || {{ echo "python3 is missing there" >&2; exit 9; }}
        mkdir -p "$HOME/.local/bin" "$HOME/.local/share/aloud"; chmod 700 "$HOME/.local/share/aloud"
        cat >"$f.new"; chmod 755 "$f.new"; mv "$f.new" "$f"
        for d in "$HOME/.agents/skills" "$HOME/.claude/skills"; do
            # a link belongs to who made it
            [ ! -d "$d" ] || [ -L "$d/aloud" ] || {{ mkdir -p "$d/aloud"; "$f" skill >"$d/aloud/SKILL.md"; }}
        done
        rm -f "$HOME/{SOCKET}"; printf %s "$HOME"'"#
    )
    .replace(MARK, &MARK.replace('`', "."))
    .replace("grep -qF", "grep -q");
    let mut child = ssh(host).arg(script).stdout(Stdio::piped()).spawn().context("could not run ssh")?;
    child.stdin.take().context("no stdin")?.write_all(client().as_bytes())?;
    let done = child.wait_with_output()?;
    let home = String::from_utf8_lossy(&done.stdout).trim().to_string();
    ensure!(done.status.success() && home.starts_with('/'), "could not prepare {host}");
    Ok(home)
}

/// Stays open, and comes back when the connection falls.
pub fn open(host: &str) -> Result<()> {
    ensure!(
        !host.is_empty() && !host.starts_with('-'),
        "`aloud remote` needs the name of a server, as for ssh"
    );
    let mut opened = false;
    loop {
        let begin = Instant::now();
        match install(host) {
            Err(error) if !opened => return Err(error),
            Err(error) => eprintln!("aloud: {error:#}; again in 5 s"),
            Ok(home) => {
                let way = format!("{home}/{SOCKET}:{}", super::turns::path().display());
                let mut command = Command::new("ssh");
                command.args(ssh(host).get_args().take_while(|arg| *arg != host)).args(["-R", &way, host]);
                // it ends when its stdin closes, which is when this program ends, in any way
                command.arg("exec cat >/dev/null");
                let mut child = command.stdin(Stdio::piped()).spawn().context("could not run ssh")?;
                eprintln!(
                    "aloud: agents on {host} can talk with you, while `aloud serve` is open here. Ctrl-C ends it"
                );
                opened = true;
                // `wait` closes the stdin of the child, if it is still there
                let stdin = child.stdin.take();
                child.wait()?;
                drop(stdin);
                if begin.elapsed() < Duration::from_secs(5) {
                    bail!(
                        "ssh ended at once: does {host} let a socket be forwarded (AllowStreamLocalForwarding)?"
                    );
                }
                eprintln!("aloud: the connection with {host} fell; again in 5 s");
            }
        }
        thread::sleep(Duration::from_secs(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::os::unix::net::UnixListener;

    #[test]
    fn the_program_for_the_server_speaks_the_same_language() {
        let folder = std::env::temp_dir().join(format!("aloud-remote-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (file, socket) = (folder.join("aloud"), folder.join("s"));
        std::fs::write(&file, client()).unwrap();
        let listener = UnixListener::bind(&socket).unwrap();
        let run = |args: &[&str]| {
            let mut command = Command::new("python3");
            command.arg(&file).args(args).env("ALOUD_SOCKET", &socket);
            command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
        };
        for (args, reply, code, out, notes, sent) in [
            (vec!["turn", "Olá.", "Hi."], ".\n=One. Two.\n", 0, "One. Two.\n", "", "\nOlá. Hi."),
            (vec!["turn"], "xpi\ng\n/Stop.\ncodex", 0, "Stop.\n", "they spoke over you", "\n"),
            (vec!["speak", "Hi."], "!", 0, "", "they said something first", "\nHi."),
            (
                vec!["turn", "--wait", "0", "Hi."],
                "xpi\n",
                4,
                "",
                "another agent is talking with them: pi",
                "\nHi.",
            ),
            (vec!["leave"], "", 0, "", "", "\n"),
            (vec!["turn"], "", 1, "", "no aloud to talk with", "\n"),
        ] {
            let child = run(&args);
            let (mut stream, _) = listener.accept().unwrap();
            let mut said = String::new();
            stream.read_to_string(&mut said).unwrap();
            assert!(said.ends_with(sent), "{args:?}: {said}");
            stream.write_all(reply.as_bytes()).unwrap();
            drop(stream);
            let done = child.wait_with_output().unwrap();
            assert_eq!(
                (done.status.code(), &*String::from_utf8_lossy(&done.stdout)),
                (Some(code), out),
                "{args:?}"
            );
            let said = String::from_utf8_lossy(&done.stderr).to_string();
            assert!(said.contains(notes) && said.is_empty() == notes.is_empty(), "{args:?}: {said}");
        }
        let child = run(&["turn", "--wait", "0.3"]);
        let kept = listener.accept().unwrap();
        assert_eq!(child.wait_with_output().unwrap().status.code(), Some(3), "nobody spoke");
        drop(kept);
        let skill = run(&["skill"]).wait_with_output().unwrap().stdout;
        assert_eq!(String::from_utf8(skill).unwrap().trim(), include_str!("../skills/aloud/SKILL.md").trim());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
