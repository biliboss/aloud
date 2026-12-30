//! `aloud serve` and `aloud turn`: an agent speaks and gets what is said next in one call, over a Unix socket.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};

/// What became of the text of a turn: the first byte of the reply.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fate {
    Spoken = b'=' as isize,
    Cut = b'/' as isize,
    Unspoken = b'!' as isize,
    /// Another agent is talking with them: its name is in place of their words.
    Refused = b'x' as isize,
}

/// Of two, the one that the agent must know.
fn worst(one: Fate, other: Fate) -> Fate {
    if one == Fate::Cut || other == Fate::Spoken { one } else { other }
}

/// Added to the number of a process of a server, by `remote.py`: here nobody can see if it still runs.
const REMOTE: i32 = 1_000_000_000;

fn runs(agent: i32) -> bool {
    agent > REMOTE || process(agent).is_some()
}

/// An agent that said nothing for this long has left.
const LEFT: Duration = Duration::from_secs(600);
/// Sentences kept while no agent takes them.
const KEPT: usize = 200;
/// First byte for the one in line whose turn came.
const GRANTED: char = 'g';
/// A line that says nothing: it only finds out if somebody still waits.
const STILL: char = '.';

/// `aloud turn`, from its side: the first line is `pid name`, with `+` before it when it does not wait for
/// words, and `-` when the agent leaves.
pub struct Call {
    pub text: String,
    agent: i32,
    name: String,
    waits: bool,
    leaves: bool,
    stream: UnixStream,
}

impl Call {
    fn read(mut stream: UnixStream) -> Option<Self> {
        let mut all = String::new();
        // whoever does not finish what it sends does not hold us
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        (&mut stream).take(1 << 20).read_to_string(&mut all).ok()?;
        let (head, text) = all.split_once('\n')?;
        let (waits, leaves) = (!head.starts_with(['+', '-']), head.starts_with('-'));
        let (agent, name) = head.trim_start_matches(['+', '-']).split_once(' ')?;
        Some(Self { text: text.into(), agent: agent.parse().ok()?, name: name.into(), waits, leaves, stream })
    }
}

/// The agent that runs this command: the first process above it that is not a shell. It stays the same between turns.
fn agent() -> (i32, String) {
    // SAFETY: only asks for a number
    let mut pid = unsafe { libc::getppid() };
    loop {
        let Some((parent, name)) = process(pid) else { return (pid, "?".into()) };
        let shell = ["sh", "bash", "zsh", "dash", "fish", "env", "timeout", "perl"].contains(&name.as_str());
        if !shell || parent <= 1 {
            return (pid, name);
        }
        pid = parent;
    }
}

/// Its parent and its name.
fn process(pid: i32) -> Option<(i32, String)> {
    // SAFETY: a plain structure, which the system fills up to the size that it gets
    let (info, count) = unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let size = size_of::<libc::proc_bsdinfo>() as i32;
        let count = libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size);
        (info, count == size)
    };
    let name = info.pbi_comm.iter().take_while(|x| **x != 0).map(|x| *x as u8).collect::<Vec<_>>();
    count.then(|| (info.pbi_ppid as i32, String::from_utf8_lossy(&name).into_owned()))
}

/// In the temporary folder of macOS, which only this user can open.
pub fn path() -> PathBuf {
    std::env::temp_dir().join("aloud.sock")
}

/// Takes the socket away at the end.
pub struct Open(PathBuf);

impl Drop for Open {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn open(tell: impl Fn(Call) + Clone + Send + 'static) -> Result<Open> {
    let path = path();
    ensure!(UnixStream::connect(&path).is_err(), "aloud serve is already open");
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).with_context(|| format!("could not open {}", path.display()))?;
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let tell = tell.clone();
            thread::spawn(move || Call::read(stream).map(tell));
        }
    });
    Ok(Open(path))
}

/// The agent that talks with them, those in line, and what was said while it did not wait.
#[derive(Default)]
pub struct Turns {
    holder: Option<(i32, String, Instant)>,
    line: VecDeque<Call>,
    /// The holder was not told yet of who is in line.
    news: bool,
    waiting: Option<UnixStream>,
    looked: Option<Instant>,
    missed: Vec<String>,
    /// They may go on: what became of the last text, for when all of it is sent.
    open: Option<Fate>,
}

impl Turns {
    /// The text to speak, if it is the turn of this agent. Another one goes to the line, and is told who talks.
    pub fn take(&mut self, mut call: Call) -> Option<String> {
        if let Some((agent, name, last)) = &self.holder
            && *agent != call.agent
            && runs(*agent)
            && (self.waiting.is_some() || last.elapsed() < LEFT)
        {
            let _ = writeln!(call.stream, "{}{name}", Fate::Refused as u8 as char);
            self.line.retain(|other| other.agent != call.agent);
            if call.waits {
                self.news = true;
                self.line.push_back(call);
            }
            return None;
        }
        if call.leaves {
            self.send();
            self.holder = None;
            return None;
        }
        self.holder = Some((call.agent, call.name, Instant::now()));
        let late = !self.missed.is_empty();
        let has_text = !call.text.trim().is_empty();
        let fate = if late && has_text { Fate::Unspoken } else { Fate::Spoken };
        if !call.waits {
            let _ = write!(call.stream, "{}", fate as u8 as char);
        } else {
            self.waiting = Some(call.stream);
            if late {
                match &mut self.open {
                    Some(open) => *open = worst(*open, fate),
                    None => self.reply(fate),
                }
            }
        }
        (!late && has_text).then_some(call.text)
    }

    /// An agent that gave up waiting, or was ended, is not there any more: its 10 minutes begin. Looks once a second.
    fn look(&mut self) {
        if self.looked.is_some_and(|last| last.elapsed() < Duration::from_secs(1)) {
            return;
        }
        self.looked = Some(Instant::now());
        if self.waiting.as_mut().is_some_and(|stream| writeln!(stream, "{STILL}").is_err()) {
            self.waiting = None;
            if let Some(holder) = &mut self.holder {
                holder.2 = Instant::now();
            }
        }
    }

    /// When the one who talked has left, the first in line that still waits. It gets what nobody took.
    pub fn next(&mut self) -> Option<String> {
        self.look();
        if self.line.is_empty()
            || self.holder.as_ref().is_some_and(|(agent, _, last)| {
                runs(*agent) && (self.waiting.is_some() || last.elapsed() < LEFT)
            })
        {
            return None;
        }
        let mut call = self.line.pop_front()?;
        self.send();
        // whoever gave up waiting is passed over
        writeln!(call.stream, "{GRANTED}").ok()?;
        (self.holder, self.waiting) = (None, None);
        self.take(call)
    }

    /// Who is in line, for the agent that talks: once for each that comes.
    fn in_line(&mut self) -> String {
        if !std::mem::take(&mut self.news) {
            return String::new();
        }
        // told again who talks: those that gave up waiting do not take it
        let holder = self.holder.as_ref().map_or("", |holder| &holder.1);
        self.line.retain_mut(|call| writeln!(call.stream, "{}{holder}", Fate::Refused as u8 as char).is_ok());
        self.line.iter().map(|call| call.name.as_str()).collect::<Vec<_>>().join(", ")
    }

    /// A sentence of theirs. The agent gets it with `send`: more may come.
    pub fn hear(&mut self, text: &str, fate: Fate) {
        self.missed.push(text.into());
        // with no agent for hours, only the last of it
        if self.missed.len() > KEPT {
            self.missed.remove(0);
        }
        self.open = Some(worst(self.open.unwrap_or(Fate::Spoken), fate));
    }

    /// Something was heard and not sent yet.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// They finished: the agent gets all of it at once.
    pub fn send(&mut self) {
        if let Some(fate) = self.open.take() {
            self.reply(fate);
        }
    }

    /// Whoever gave up waiting gets nothing, and the words stay for the next one.
    fn reply(&mut self, fate: Fate) {
        if let Some(mut stream) = self.waiting.take() {
            let reply = format!("{}{}\n{}", fate as u8 as char, self.missed.join(" "), self.in_line());
            if stream.write_all(reply.as_bytes()).is_ok() {
                self.missed.clear();
                if let Some(holder) = &mut self.holder {
                    holder.2 = Instant::now();
                }
            }
        }
    }
}

/// How a turn ended, for the agent.
pub struct Reply {
    pub fate: Fate,
    /// What they said, or the name of the agent that talks with them when this one was refused.
    pub text: String,
    /// The agents in line.
    pub line: String,
}

pub enum Ask<'a> {
    Say(&'a str),
    Leave,
}

/// Speaks and gives what is said next, or nothing when nobody spoke for `wait`. With no time to wait, no words.
pub fn turn(ask: Ask, wait: Option<Duration>) -> Result<Option<Reply>> {
    // it may be opening
    let mut tries = 50;
    let mut stream = loop {
        match UnixStream::connect(path()) {
            Err(_) if tries > 0 => tries -= 1,
            done => break done.context("no aloud to talk with: run `aloud serve` first")?,
        }
        thread::sleep(Duration::from_millis(100));
    };
    let (agent, name) = agent();
    let place = std::env::current_dir().ok().and_then(|path| Some(path.file_name()?.to_str()?.to_owned()));
    let place = place.map(|place| format!(" in {place}")).unwrap_or_default();
    let (mark, text) = match ask {
        Ask::Leave => ("-", ""),
        Ask::Say(text) if wait == Some(Duration::ZERO) => ("+", text),
        Ask::Say(text) => ("", text),
    };
    // a folder may have a line break in its name
    let who = format!("{name}{place}").replace(char::is_control, " ");
    write!(stream, "{mark}{agent} {who}\n{text}")?;
    stream.shutdown(Shutdown::Write)?;
    let end = wait.filter(|_| mark.is_empty()).map(|wait| Instant::now() + wait);
    let mut stream = BufReader::new(stream);
    let mut refused = None;
    loop {
        if let Some(end) = end {
            let left = end.saturating_duration_since(Instant::now());
            // macOS refuses it when the other side has closed: then all of the reply is here, and nothing waits
            let _ = stream.get_ref().set_read_timeout(Some(left.max(Duration::from_millis(1))));
        }
        let mut line = String::new();
        match stream.read_line(&mut line) {
            Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(refused),
            done => done?,
        };
        let text = line.trim_end().get(1..).unwrap_or_default().to_owned();
        let fate = match line.chars().next() {
            Some('=') => Fate::Spoken,
            Some('/') => Fate::Cut,
            Some('!') => Fate::Unspoken,
            Some('x') => {
                refused = Some(Reply { fate: Fate::Refused, text, line: String::new() });
                continue;
            }
            Some(STILL) => continue,
            Some(GRANTED) => {
                refused = None;
                continue;
            }
            _ if refused.is_some() || mark == "-" => return Ok(refused),
            _ => bail!("aloud serve closed, or another turn of this agent took the place of this one"),
        };
        let mut line = String::new();
        stream.read_line(&mut line)?;
        return Ok(Some(Reply { fate, text, line }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(agent: i32, waits: bool, text: &str) -> (UnixStream, Call) {
        let (client, stream) = UnixStream::pair().unwrap();
        (client, Call { text: text.into(), agent, name: format!("a{agent}"), waits, leaves: false, stream })
    }

    fn read(mut stream: UnixStream) -> String {
        let mut text = String::new();
        stream.read_to_string(&mut text).unwrap();
        text
    }

    impl Turns {
        fn said(&mut self, text: &str, fate: Fate) {
            self.hear(text, fate);
            self.send();
        }
    }

    #[test]
    fn sentences_go_together_after_the_long_pause() {
        let mut turns = Turns::default();
        let (client, one) = call(1, true, "Hi.");
        assert!(turns.take(one).is_some());
        turns.hear("One.", Fate::Cut);
        // the agent speaks while they may go on: not heard, and nothing is sent early
        let (between, two) = call(1, false, "Wait.");
        assert_eq!((turns.take(two), read(between)), (None, "!".into()));
        turns.hear("Two.", Fate::Spoken);
        assert!(turns.is_open());
        turns.send();
        assert!(!turns.is_open());
        assert_eq!(read(client), "/One. Two.\n");
    }

    #[test]
    fn nothing_said_is_lost_and_no_old_answer_is_spoken() {
        let mut turns = Turns::default();
        let (gave_up, one) = call(1, true, "Hi.");
        assert_eq!(turns.take(one).unwrap(), "Hi.");
        drop(gave_up);
        turns.said("One.", Fate::Spoken);
        let (client, only_speaks) = call(1, false, "Late.");
        assert_eq!(turns.take(only_speaks), None);
        assert_eq!(read(client), "!");
        turns.said("Two.", Fate::Spoken);
        let (client, late) = call(1, true, "Late.");
        assert_eq!(turns.take(late), None);
        assert_eq!(read(client), "!One. Two.\n");
        let (client, next) = call(1, true, "Yes.");
        assert_eq!(turns.take(next).unwrap(), "Yes.");
        turns.said("Stop.", Fate::Cut);
        assert_eq!(read(client), "/Stop.\n");
    }

    #[test]
    fn who_gave_up_waiting_does_not_keep_the_place_and_nothing_is_lost() {
        let me = std::process::id() as i32;
        let mut turns = Turns::default();
        let (gave_up, one) = call(me, true, "Hi.");
        assert!(turns.take(one).is_some());
        let (second, two) = call(-5, true, "Me too.");
        assert_eq!(turns.take(two), None);
        drop(gave_up);
        assert_eq!(turns.next(), None, "it has 10 minutes to come back");
        assert!(turns.waiting.is_none());
        turns.said("Anybody?", Fate::Spoken);
        turns.holder = None;
        assert_eq!(turns.next(), None, "they said something first");
        assert_eq!(read(second), format!("xa{me}\ng\n!Anybody?\n"));
    }

    #[test]
    fn a_second_agent_waits_in_line_until_the_first_leaves() {
        let me = std::process::id() as i32;
        let mut turns = Turns::default();
        let (first, one) = call(me, true, "Hi.");
        assert!(turns.take(one).is_some());
        let (refused, two) = call(-5, false, "Me too.");
        assert_eq!(turns.take(two), None);
        assert_eq!(read(refused), format!("xa{me}\n"));
        let (gave_up, three) = call(-6, true, "And me.");
        let (second, two) = call(-5, true, "Me too.");
        assert_eq!((turns.take(three), turns.take(two)), (None, None));
        drop(gave_up);
        turns.said("Hello.", Fate::Spoken);
        assert_eq!(read(first), "=Hello.\na-5", "the first one has the words, and who still waits");
        assert_eq!(turns.next(), None);
        // what they said and was not sent yet is for the one that leaves
        let (first, one) = call(me, true, "");
        assert_eq!(turns.take(one), None);
        turns.hear("Wait.", Fate::Spoken);
        let (_first, mut leaves) = call(me, false, "");
        leaves.leaves = true;
        assert_eq!(turns.take(leaves), None);
        assert_eq!(read(first), "=Wait.\n");
        assert_eq!(turns.next().unwrap(), "Me too.");
        turns.said("Good.", Fate::Spoken);
        assert_eq!(read(second), format!("xa{me}\nxa{me}\ng\n=Good.\n"));
    }
}
