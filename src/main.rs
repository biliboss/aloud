//! aloud: voice in and out for any program. What you say goes to stdout, what comes on stdin is spoken, and it stops
//! speaking when you speak.

mod cutter;
mod ears;
mod harness;
mod remote;
mod resample;
mod sound;
mod talk;
mod turns;
mod words;

use std::cell::Cell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::io::{IsTerminal, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use ears::Heard;
use harness::{Harness, Thought};
use sound::{Made, Speaker};
use talk::{Order, Talk};
use turns::{Ask, Fate, Reply, Turns};

const USE: &str = "\
aloud: voice in and out for any program, on this Mac

  aloud                       what you say goes to stdout, a line for each sentence; what comes on stdin is spoken
  aloud --harness COMMAND     a conversation with a program that answers
        \"claude\" and \"pi\" stay open and stream; they take their own flags: \"claude --model haiku\"
        any other command runs for each answer: the conversation on its stdin, the answer on its stdout
  aloud --acp COMMAND         the same with an agent that speaks the Agent Client Protocol on stdio
  aloud listen [FILE.wav|-]   only what is said: by you, or in a recording
  aloud speak [TEXT...]       only speaks: the text, or stdin while it comes
  aloud serve                 stays open for the turns of an agent
  aloud turn [TEXT...]        speaks the text there, waits, and writes what is said next: one call for each turn
  aloud leave                 gives the place to the next agent in line
  aloud magic [WORD]          the word that pauses it, and brings it back when said again (abracadabra), or a new one
  aloud remote SERVER         agents on that server talk with you here: `serve` stays on this Mac, ssh joins them
  aloud voices                the voices of this Mac
  aloud skill                 how an agent uses this program, as a SKILL.md
  aloud licenses              what is inside, and whose it is

  --lang en|es|it|pt          default: the language of this Mac, or en
  --voice NAME                default: the best of this Mac for the language
  --pause SECONDS             the quiet that ends a sentence (1.0); over 1.5 the recognizer may end it by itself
  --hold SECONDS              serve: the quiet after which the agent gets all you said, in one turn (2.5)
  --wait SECONDS              how long a turn waits for them; then it ends with 3 (default: for ever; 0 only speaks)
  --from FILE.wav             in place of the microphone; again for the next turn; +FILE.wav comes over the answer
  --mute                      plays in silence
  -v, --verbose               times and unfinished words, on stderr

Words that it always gets wrong: put them in ~/.config/aloud/dictionary/mine.yaml, as `meant: [heard, heard]`.
It stops speaking at your first word. \"Yeah\", \"ok\" and the like only lower its voice.";

const LANGS: [&str; 4] = ["en", "es", "it", "pt"];
const QUIETER: f32 = 0.25;
/// Made ahead of what you hear: 10 s.
const AHEAD: usize = 480_000;
/// Quiet after which an agent gets all that they said.
const HOLD: f32 = 2.5;

static STOPPED: AtomicBool = AtomicBool::new(false);
/// Which one stopped it.
static SIGNAL: AtomicI32 = AtomicI32::new(0);
/// The main loop runs, and sees `STOPPED` and `UNREAD`.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Nobody reads stdout any more.
static UNREAD: AtomicBool = AtomicBool::new(false);

enum Event {
    Heard(Heard),
    Thought(u64, Thought),
    Made(Made),
    /// To speak, from stdin.
    Line(String),
    EndOfInput,
    /// An agent in `aloud turn`.
    Turn(turns::Call),
    End,
}

/// To the main loop, and wakes it.
#[derive(Clone)]
struct Inbox(Sender<Event>);

impl Inbox {
    fn put(&self, event: Event) {
        let _ = self.0.send(event);
        // SAFETY: both calls are good from any thread
        unsafe { CFRunLoopStop(CFRunLoopGetMain()) };
    }
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopDefaultMode: *const c_void;
    fn CFRunLoopGetMain() -> *mut c_void;
    fn CFRunLoopStop(run_loop: *mut c_void);
    fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, one: u8) -> i32;
}

#[derive(Default)]
struct Options {
    words: Vec<String>,
    harness: Option<(String, bool)>,
    lang: Option<String>,
    voice: Option<String>,
    pause: Option<f32>,
    hold: Option<f32>,
    wait: Option<f32>,
    from: Vec<String>,
    mute: bool,
    verbose: bool,
}

fn options(args: impl Iterator<Item = String>) -> Result<Options> {
    let mut out = Options::default();
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--harness" => out.harness = Some((value()?, false)),
            "--acp" => out.harness = Some((value()?, true)),
            "--lang" => out.lang = Some(value()?),
            "--voice" => out.voice = Some(value()?),
            "--hold" => out.hold = Some(value()?.parse().context("--hold needs seconds")?),
            "--pause" => out.pause = Some(value()?.parse().context("--pause needs seconds")?),
            "--wait" => out.wait = Some(value()?.parse().context("--wait needs seconds")?),
            "--from" => out.from.push(value()?),
            "--mute" => out.mute = true,
            "-v" | "--verbose" => out.verbose = true,
            "--" => {
                out.words.extend(args);
                break;
            }
            _ if arg.starts_with('-') && arg.len() > 1 => bail!("no option {arg}: see aloud --help"),
            _ => out.words.push(arg),
        }
    }
    if let Some(lang) = &out.lang {
        ensure!(LANGS.contains(&lang.as_str()), "--lang takes one of {}", LANGS.join(", "));
    }
    ensure!(out.hold.is_none_or(|hold| (0.0..=30.0).contains(&hold)), "--hold takes 0 to 30 seconds");
    ensure!(out.pause.is_none_or(|pause| (0.3..=10.0).contains(&pause)), "--pause takes 0.3 to 10 seconds");
    ensure!(out.wait.is_none_or(|wait| (0.0..=1e6).contains(&wait)), "--wait takes 0 seconds or more");
    Ok(out)
}

fn main() {
    if let Err(error) = start() {
        eprintln!("aloud: {error:#}");
        std::process::exit(1);
    }
    if STOPPED.load(Relaxed) {
        std::process::exit(128 + SIGNAL.load(Relaxed));
    }
}

fn start() -> Result<()> {
    if std::env::args().skip(1).any(|arg| arg == "-h" || arg == "--help") {
        put(USE);
        return Ok(());
    }
    if std::env::args().nth(1).is_some_and(|arg| arg == "-V" || arg == "--version") {
        put(concat!("aloud ", env!("CARGO_PKG_VERSION")));
        return Ok(());
    }
    let mut options = options(std::env::args().skip(1))?;
    let lang = options.lang.clone().unwrap_or_else(usual_lang);
    let mut words = std::mem::take(&mut options.words).into_iter();
    let verb = words.next();
    let rest: Vec<String> = words.collect();
    ensure!(verb.is_none() || options.harness.is_none(), "--harness and --acp take no command after them");
    match (verb.as_deref(), &rest[..]) {
        (Some("skill"), []) => put(include_str!("../skills/aloud/SKILL.md").trim_end()),
        (Some("magic"), []) => put(&magic_word()),
        (Some("magic"), word) => {
            let word = word.join(" ");
            // a short one is part of other words, and would pause it in the middle of a sentence
            ensure!(
                word.chars().filter(|x| x.is_alphanumeric()).count() >= 6,
                "the magic word needs 6 letters"
            );
            ensure!(word.split_whitespace().count() <= 4, "the magic word takes 4 words at most");
            let file = magic_file();
            std::fs::create_dir_all(file.parent().context("no folder")?)?;
            std::fs::write(&file, word + "\n")
                .with_context(|| format!("could not write {}", file.display()))?;
        }
        (Some("licenses"), []) => {
            put(include_str!("../LICENSE"));
            put(include_str!("../THIRD-PARTY.md"));
            put(include_str!("../vendor/tinyasr/LICENSE"));
        }
        (Some("voices"), []) => {
            for (name, lang, quality, _) in sound::voices() {
                put(&format!(
                    "{lang}\t{name}\t{}",
                    ["", "default", "enhanced", "premium"][quality.clamp(0, 3) as usize]
                ));
            }
        }
        (Some("listen"), [file]) => return ears::transcribe(&lang, &wav(file)?, |text| put(&text)),
        (Some("listen"), []) => return converse(&options, &lang, Input::None),
        (Some("speak"), []) => return converse(&options, &lang, Input::Only),
        (Some("speak"), text) => return converse(&options, &lang, Input::Text(text.join(" "))),
        (Some("serve"), []) => return converse(&options, &lang, Input::Turns),
        (Some("remote"), [host]) => return remote::open(host),
        (Some("remote"), _) => bail!("`aloud remote` needs the name of a server, as for ssh"),
        (Some("leave"), []) => {
            if let Some(Reply { text, .. }) = turns::turn(Ask::Leave, None)? {
                bail!("it is {text} that talks with them");
            }
        }
        (Some("turn"), text) => {
            let wait = options.wait.map(Duration::from_secs_f32);
            match turns::turn(Ask::Say(&text.join(" ")), wait)? {
                Some(Reply { fate, text, line }) => {
                    match fate {
                        Fate::Spoken => {}
                        Fate::Cut => eprintln!("aloud: they spoke over you: they did not hear all of it"),
                        Fate::Unspoken if text.is_empty() => {
                            eprintln!("aloud: not spoken: they said something first; `aloud turn` gives it")
                        }
                        Fate::Unspoken => eprintln!("aloud: not spoken: they had already said this"),
                        Fate::Refused => {
                            eprintln!("aloud: not spoken: another agent is talking with them: {text}");
                            std::process::exit(4);
                        }
                    }
                    if !line.is_empty() {
                        eprintln!(
                            "aloud: also wants to talk with them: {line}. Ask them; on a yes, run `aloud leave`"
                        );
                    }
                    if options.wait != Some(0.0) {
                        put(&text);
                    }
                }
                None => std::process::exit(3),
            }
        }
        (None, _) => {
            let input = if options.harness.is_some() { Input::None } else { Input::Both };
            return converse(&options, &lang, input);
        }
        (Some(other), _) => bail!("no command {other}: see aloud --help"),
    }
    Ok(())
}

/// What it says when it opens.
fn hello(lang: &str) -> &'static str {
    match lang {
        "pt" => "Oi, estou te ouvindo.",
        "es" => "Hola, te escucho.",
        "it" => "Ciao, ti ascolto.",
        _ => "Hi, I'm listening.",
    }
}

/// What it says when the magic word pauses it, and when it comes back.
fn pause_words(lang: &str) -> [&'static str; 2] {
    match lang {
        "pt" => ["Pausado.", "Voltei."],
        "es" => ["En pausa.", "He vuelto."],
        "it" => ["In pausa.", "Sono tornato."],
        _ => ["Paused.", "I'm back."],
    }
}

fn magic_file() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config/aloud/magic.txt")
}

/// Read each time, so that a new word works at once.
fn magic_word() -> String {
    let word = std::fs::read_to_string(magic_file()).unwrap_or_default();
    if word.trim().is_empty() { "abracadabra".into() } else { word.trim().into() }
}

/// What it says at a short pause: it heard them, and they may go on.
fn moments(lang: &str) -> &'static [&'static str] {
    match lang {
        "pt" => &["Ok.", "Certo.", "Entendi."],
        "es" => &["Vale.", "Bien.", "Entiendo."],
        "it" => &["Ok.", "Va bene.", "Capito."],
        _ => &["Ok.", "Right.", "Got it."],
    }
}

fn usual_lang() -> String {
    // SAFETY: reads a string of the system
    let code = unsafe { objc2_avf_audio::AVSpeechSynthesisVoice::currentLanguageCode() }.to_string();
    LANGS.into_iter().find(|lang| code.starts_with(lang)).unwrap_or("en").into()
}

/// A line on stdout. When nobody reads it any more, there is nothing left to do.
fn put(text: &str) {
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{text}").and_then(|()| out.flush()).is_err() {
        if !RUNNING.load(Relaxed) {
            std::process::exit(0);
        }
        UNREAD.store(true, Relaxed);
    }
}

/// What to speak, and from where.
#[derive(PartialEq)]
enum Input {
    /// Nothing from stdin.
    None,
    /// stdin, and no ears.
    Only,
    /// stdin and ears.
    Both,
    /// `aloud turn`, and ears.
    Turns,
    Text(String),
}

fn converse(options: &Options, lang: &str, input: Input) -> Result<()> {
    let begin = Instant::now();
    let (send, inbox) = channel();
    let send = Inbox(send);
    let (microphone, sound) = channel();
    let ears = matches!(input, Input::None | Input::Both | Input::Turns);
    let clips = options.from.iter().map(|name| Clip::read(name)).collect::<Result<Vec<_>>>()?;
    let live = ears && clips.is_empty();
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        // SAFETY: the handler does only what a handler may
        unsafe { libc::signal(signal, stopped as *const () as libc::sighandler_t) };
    }
    let voice = sound::voice(options.voice.as_deref(), lang)?;
    let turns = input == Input::Turns;
    // before what takes long: who calls now waits until it is ready
    let _open = if turns {
        let to = send.clone();
        Some(turns::open(move |call| to.put(Event::Turn(call)))?)
    } else {
        None
    };
    if ears {
        let to = send.clone();
        let pause = Duration::from_secs_f32(options.pause.unwrap_or(1.0));
        ears::listen(lang, pause, sound, move |heard| to.put(Event::Heard(heard)))?;
    }
    let harness = match &options.harness {
        Some((command, acp)) => {
            let to = send.clone();
            let tell = Arc::new(move |turn, thought| to.put(Event::Thought(turn, thought)));
            Some(Harness::open(command, *acp, lang, options.verbose, tell)?)
        }
        None => None,
    };
    let to = send.clone();
    let volume = if options.mute { 0.0 } else { 1.0 };
    let made = move |made| to.put(Event::Made(made));
    let mut speaker = Speaker::open(voice, volume, live.then(|| microphone.clone()), made)?;
    if ears {
        // the first use loads the voice, over a second: before anybody waits. Of no turn, so nobody hears it
        speaker.say(0, 0, "Ok.");
    }
    if options.verbose {
        eprintln!("[ready in {} ms]", begin.elapsed().as_millis());
    }
    if live && std::io::stderr().is_terminal() {
        eprintln!("Speak. Ctrl-C ends it.");
    }

    let state = Arc::new(State::default());
    match &input {
        Input::Text(text) => {
            send.put(Event::Line(text.clone()));
            send.put(Event::EndOfInput);
        }
        Input::Only | Input::Both => read_stdin(send.clone(), state.clone()),
        Input::None | Input::Turns => {}
    }
    if ears && !clips.is_empty() {
        let state = state.clone();
        thread::spawn(move || {
            play_clips(&clips, &microphone, &state);
            send.put(Event::End);
        });
    }
    let mut session = Session {
        talk: Talk::default(),
        held: Held::default(),
        backlog: VecDeque::new(),
        harness,
        turns: turns.then(Turns::default),
        cut: false,
        owed: false,
        hold: Duration::from_secs_f32(options.hold.unwrap_or(HOLD)),
        moments: moments(lang).iter().cycle(),
        only_a_moment: false,
        paused: false,
        lang: lang.into(),
        speaker,
        state,
        clock: Clock::default(),
        verbose: options.verbose,
    };
    if session.converses() {
        // so they hear that it is open, and in which language
        session.only_a_moment = true;
        session.note(|| format!("hello: {}", hello(lang)));
        session.backlog.push_back(hello(lang).into());
    }
    session.run(&inbox)
}

/// The loop sees the flag within 50 ms. Before the loop, or the second time, it ends at once.
extern "C" fn stopped(signal: i32) {
    SIGNAL.store(signal, Relaxed);
    if STOPPED.swap(true, Relaxed) || !RUNNING.load(Relaxed) {
        harness::kill();
        // SAFETY: good inside a signal handler
        unsafe { libc::_exit(128 + signal) };
    }
}

/// Sentence by sentence, while it comes: the program that writes may still be thinking.
/// It reads no more than is near to be spoken, so whoever writes waits.
fn read_stdin(send: Inbox, state: Arc<State>) {
    thread::spawn(move || {
        let mut cutter = cutter::Cutter::default();
        let (mut buffer, mut bytes) = ([0; 4096], Vec::new());
        let mut input = std::io::stdin().lock();
        while let Ok(count @ 1..) = input.read(&mut buffer) {
            bytes.extend_from_slice(&buffer[..count]);
            for text in cutter.push(&cutter::text(&mut bytes)) {
                state.waiting.fetch_add(1, Relaxed);
                send.put(Event::Line(text));
            }
            while state.waiting.load(Relaxed) > 100 {
                thread::sleep(Duration::from_millis(50));
            }
        }
        cutter.rest().into_iter().for_each(|text| send.put(Event::Line(text)));
        send.put(Event::EndOfInput);
    });
}

/// The answer to a guess, until you finish: its words and its sound.
#[derive(Default)]
struct Held {
    lines: Vec<String>,
    sounds: Vec<Vec<f32>>,
}

/// The moments of one turn, for `--verbose`.
#[derive(Default)]
struct Clock {
    voice_end: Option<Instant>,
    /// When it was sure that you finished.
    sure: Option<Instant>,
    thought: Option<Instant>,
    /// When the voice that may interrupt began.
    over: Cell<Option<Instant>>,
    /// The last word of a sentence that is not finished.
    word: Option<Instant>,
}

/// What `--from` needs to know to speak at the right moment.
#[derive(Default)]
struct State {
    answering: AtomicBool,
    /// Sentences understood, also those that got no answer.
    sentences: AtomicU64,
    playing: AtomicBool,
    /// Lines from stdin that were not given to the voice yet.
    waiting: AtomicUsize,
}

struct Session {
    talk: Talk,
    held: Held,
    /// From stdin, not yet given to the voice.
    backlog: VecDeque<String>,
    harness: Option<Harness>,
    turns: Option<Turns>,
    /// They spoke over the last text of a turn.
    cut: bool,
    /// They wait to know that they were heard.
    owed: bool,
    /// The long pause.
    hold: Duration,
    moments: std::iter::Cycle<std::slice::Iter<'static, &'static str>>,
    /// The last words were of `moments`, not of the agent.
    only_a_moment: bool,
    /// By the magic word: only that word is heard until it comes again.
    paused: bool,
    lang: String,
    speaker: Speaker,
    state: Arc<State>,
    clock: Clock,
    verbose: bool,
}

impl Session {
    /// Whatever ends it, the agent gets what they said before.
    fn run(&mut self, inbox: &Receiver<Event>) -> Result<()> {
        RUNNING.store(true, Relaxed);
        let end = self.converse(inbox);
        if let Some(turns) = &mut self.turns {
            turns.send();
        }
        end
    }

    fn converse(&mut self, inbox: &Receiver<Event>) -> Result<()> {
        let mut no_more = false;
        while !STOPPED.load(Relaxed) && !UNREAD.load(Relaxed) {
            while let Ok(event) = inbox.try_recv() {
                match event {
                    Event::End => return Ok(()),
                    Event::EndOfInput => no_more = true,
                    Event::Line(text) => {
                        self.only_a_moment = false;
                        self.backlog.push_back(text);
                    }
                    Event::Turn(call) => {
                        let text = self.turns.as_mut().and_then(|turns| turns.take(call));
                        self.speak(text);
                    }
                    event => {
                        for order in self.event(event)? {
                            self.obey(order)?;
                        }
                    }
                }
            }
            let text = self.turns.as_mut().and_then(Turns::next);
            self.speak(text);
            self.ask_for_a_moment();
            self.send_all();
            self.talk.played(self.speaker.played(self.talk.turn()));
            while !self.paused
                && !self.somebody_speaks()
                && self.talk.hungry(AHEAD)
                && let Some(text) = self.backlog.pop_front()
            {
                if let Some(order) = self.talk.line(&text) {
                    self.obey(order)?;
                }
            }
            self.state.waiting.store(self.backlog.len(), Relaxed);
            let busy = self.talk.answering() || self.turns.as_ref().is_some_and(Turns::is_open);
            if self.state.answering.swap(busy, Relaxed) && !busy {
                self.state.playing.store(false, Relaxed);
            }
            if no_more && !self.talk.answering() && self.backlog.is_empty() {
                return Ok(());
            }
            if let Some(why) = self.speaker.broken() {
                bail!(why);
            }
            // any event ends the wait
            // SAFETY: the main thread runs its own loop
            unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, 1) };
        }
        Ok(())
    }

    /// At a short pause they hear at once that their words arrived. The agent knows nothing of it: they may go on.
    fn ask_for_a_moment(&mut self) {
        if !std::mem::take(&mut self.owed) || self.somebody_speaks() || self.talk.answering() {
            return;
        }
        if let Some(text) = self.moments.next() {
            self.only_a_moment = true;
            self.note(|| format!("a moment: {text}"));
            self.backlog.push_back((*text).into());
        }
    }

    /// At a long pause the agent gets all of it, in one turn.
    fn send_all(&mut self) {
        let over = self.clock.voice_end.is_none_or(|end| end.elapsed() > self.hold);
        if over
            && !self.somebody_speaks()
            && let Some(turns) = self.turns.as_mut().filter(|turns| turns.is_open())
        {
            turns.send();
            self.note(|| "sent to the agent".into());
        }
    }

    /// The text of a turn.
    fn speak(&mut self, text: Option<String>) {
        if let Some(text) = text {
            if self.paused {
                // when they come back they hear the last thing, not all of them, and the agent is told
                self.cut |= !self.backlog.is_empty() && !self.only_a_moment;
                self.backlog.clear();
            } else {
                self.cut = false;
            }
            self.owed = false;
            self.only_a_moment = false;
            // the times are of the first answer to a sentence
            match self.clock.thought {
                None => self.clock.thought = Some(Instant::now()),
                Some(_) => self.clock.sure = None,
            }
            let mut cutter = cutter::Cutter::default();
            self.backlog.extend(cutter.push(&text));
            self.backlog.extend(cutter.rest());
        }
    }

    /// What comes on stdin waits for them to finish. A word that never became a sentence was noise: 2 s are enough.
    fn somebody_speaks(&self) -> bool {
        self.clock.over.get().is_some()
            || self.clock.word.is_some_and(|word| word.elapsed() < Duration::from_secs(2))
    }

    /// With an agent, not only writing what it hears.
    fn converses(&self) -> bool {
        self.harness.is_some() || self.turns.is_some()
    }

    /// The magic word pauses, and the same word comes back. What they said before it, or after it when they come
    /// back, is for the agent. A text of the agent that was not heard waits, or the agent is told.
    fn magic(&mut self, before: &str, after: &str, voice_end: Instant) -> Result<Vec<Order>> {
        if !self.paused && !before.is_empty() {
            // nobody answers now: with a harness it stays in the history
            self.sentence(before, voice_end);
        }
        self.clock = Clock::default();
        self.owed = false;
        let cut = self.cut || (self.talk.answering() && !self.only_a_moment);
        let hush = self.talk.drop_all();
        let mut kept = std::mem::take(&mut self.backlog);
        self.obey(hush)?;
        if self.only_a_moment {
            kept.clear();
        }
        self.cut = cut;
        self.only_a_moment = kept.is_empty();
        self.backlog = kept;
        self.paused = !self.paused;
        let text = pause_words(&self.lang)[usize::from(!self.paused)];
        self.note(|| format!("{}: {text}", if self.paused { "paused" } else { "back" }));
        if !self.paused && !after.is_empty() {
            return Ok(self.sentence(after, voice_end));
        }
        // with no agent it says nothing of its own
        Ok(if self.converses() { self.talk.line(text).into_iter().collect() } else { Vec::new() })
    }

    /// They finished a sentence.
    fn sentence(&mut self, text: &str, voice_end: Instant) -> Vec<Order> {
        self.talk.played(self.speaker.played(self.talk.turn()));
        self.clock.word = None;
        self.clock.voice_end = Some(voice_end);
        self.clock.sure = Some(Instant::now());
        let orders = self.talk.said(text);
        if orders.is_empty() {
            self.note(|| format!("only listening: {text}"));
        } else if self.harness.is_some() {
            put(&format!("you: {text}"));
        } else {
            put(text);
            if let Some(turns) = &mut self.turns {
                // a text that came while they spoke answers the past
                let fate = match (self.backlog.is_empty(), self.cut) {
                    (_, true) => Fate::Cut,
                    (false, _) if !self.only_a_moment => Fate::Unspoken,
                    _ => Fate::Spoken,
                };
                self.backlog.clear();
                self.cut = false;
                turns.hear(text, fate);
                self.owed = true;
                self.clock.thought = None;
            }
        }
        orders
    }

    fn event(&mut self, event: Event) -> Result<Vec<Order>> {
        let mut orders = Vec::new();
        match event {
            Event::Heard(Heard::Sentence { text, voice_end }) => {
                self.state.sentences.fetch_add(1, Relaxed);
                orders = match talk::around(&text, &magic_word()) {
                    Some((before, after)) => self.magic(before, after, voice_end)?,
                    None if self.paused => orders,
                    None => self.sentence(&text, voice_end),
                };
            }
            Event::Heard(Heard::Deaf) => {
                bail!("it cannot hear any more, by an error of its own: start again")
            }
            Event::Heard(_) if self.paused => {}
            Event::Heard(Heard::Voice { on, since }) => {
                self.clock.over.set(on.then_some(since));
                orders.extend(self.talk.voice(on));
            }
            // without a harness there is nobody to ask before you finish
            Event::Heard(Heard::Quiet(on)) if self.harness.is_some() => {
                self.talk.magic = magic_word();
                orders.extend(self.talk.quiet(on));
            }
            Event::Heard(Heard::Words(text)) => {
                self.clock.word = Some(Instant::now());
                self.note(|| format!("… {text}"));
                orders.extend(self.talk.hearing(&text));
            }
            Event::Thought(_, Thought::Gone) => bail!("the harness closed: -v shows what it said"),
            Event::Thought(turn, Thought::Sentence(text)) => {
                if let Some(order) = self.talk.sentence(turn, &text) {
                    self.clock.thought.get_or_insert_with(Instant::now);
                    if self.talk.guessing() {
                        self.held.lines.push(text)
                    } else {
                        put(&format!("ai: {text}"))
                    }
                    orders.push(order);
                }
            }
            Event::Thought(turn, end) => {
                if let Thought::Failed(why) = end
                    && turn == self.talk.turn()
                {
                    if self.talk.guessing() {
                        // the finished sentence asks again
                        self.talk.forget_guess();
                        return Ok(orders);
                    }
                    eprintln!("aloud: no answer: {why}");
                }
                self.talk.answer_complete(turn);
            }
            Event::Made(Made { turn, sentence, sound }) => {
                let last = sound.is_empty();
                if self.talk.made(turn, sentence, sound.len(), last) && !last {
                    if self.talk.guessing() { self.held.sounds.push(sound) } else { self.play(turn, &sound)? }
                }
                if last {
                    self.speaker.made_one();
                }
            }
            _ => {}
        }
        Ok(orders)
    }

    fn obey(&mut self, order: Order) -> Result<()> {
        if matches!(order, Order::Ask { .. } | Order::Guess { .. } | Order::Hush) {
            self.held = Held::default();
            self.clock.thought = None;
        }
        match order {
            Order::Ask { turn } => match &self.harness {
                Some(harness) => harness.ask(turn, self.talk.history()),
                None => self.talk.answer_complete(turn),
            },
            Order::Guess { turn } => {
                self.speaker.hush();
                if let Some(harness) = &self.harness {
                    harness.ask(turn, &self.talk.asking());
                }
            }
            Order::Go => {
                let held = std::mem::take(&mut self.held);
                held.lines.iter().for_each(|text| put(&format!("ai: {text}")));
                for sound in held.sounds {
                    self.play(self.talk.turn(), &sound)?;
                }
            }
            Order::Say { turn, sentence, text } => self.speaker.say(turn, sentence, &text),
            Order::Duck => self.speaker.volume(QUIETER),
            Order::Unduck => self.speaker.volume(1.0),
            Order::Hush => {
                self.state.playing.store(false, Relaxed);
                self.backlog.clear();
                let speaking = self.speaker.played(self.talk.turn() - 1) > 0;
                self.cut |= !self.only_a_moment;
                self.speaker.hush();
                if let Some(harness) = &self.harness {
                    harness.stop();
                }
                if let Some(since) = self.clock.over.get().filter(|_| speaking) {
                    self.note(|| {
                        format!("stopped {} ms after you began to speak", since.elapsed().as_millis())
                    });
                }
            }
        }
        Ok(())
    }

    fn play(&self, turn: u64, sound: &[f32]) -> Result<()> {
        self.speaker.play(turn, sound)?;
        if !self.state.playing.swap(true, Relaxed)
            && let (Some(end), Some(sure), Some(thought)) =
                (self.clock.voice_end, self.clock.sure, self.clock.thought)
        {
            let after = |moment: Instant| moment.saturating_duration_since(end).as_millis();
            self.note(|| {
                format!(
                    "{} ms after your voice: sure that you finished at {}, first sentence at {}",
                    end.elapsed().as_millis(),
                    after(sure),
                    after(thought)
                )
            });
        }
        Ok(())
    }

    fn note(&self, text: impl Fn() -> String) {
        if self.verbose {
            eprintln!("[{}]", text());
        }
    }
}

/// A recording at 16 kHz, one channel.
fn wav(path: &str) -> Result<Vec<f32>> {
    let input: Box<dyn Read> = if path == "-" {
        Box::new(std::io::stdin().lock())
    } else {
        Box::new(std::io::BufReader::new(
            std::fs::File::open(path).with_context(|| format!("could not open {path}"))?,
        ))
    };
    let mut file = hound::WavReader::new(input).with_context(|| format!("{path} is not a WAV file"))?;
    let spec = file.spec();
    let all: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => file.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let full = (1_i64 << (spec.bits_per_sample - 1)) as f32;
            file.samples::<i32>().map(|x| x.map(|x| x as f32 / full)).collect::<Result<_, _>>()?
        }
    };
    let channels = usize::from(spec.channels);
    let one: Vec<f32> =
        all.chunks(channels).map(|frame| frame.iter().sum::<f32>() / channels as f32).collect();
    Ok(resample::Resampler::new(f64::from(spec.sample_rate), resample::RATE).push(&one))
}

/// A recording that takes the place of the microphone.
struct Clip {
    over: bool,
    sound: Vec<f32>,
}

impl Clip {
    fn read(name: &str) -> Result<Self> {
        let (over, path) = name.strip_prefix('+').map_or((false, name), |path| (true, path));
        Ok(Self { over, sound: wav(path)? })
    }
}

/// At the speed of a microphone: 20 ms every 20 ms, silence between the clips.
fn play_clips(clips: &[Clip], microphone: &Sender<Vec<f32>>, state: &State) {
    let step = Duration::from_millis(20);
    let mut next = Instant::now();
    let mut feed = |sound: &[f32]| {
        let mut piece = sound.to_vec();
        piece.resize(320, 0.0);
        let _ = microphone.send(piece);
        next += step;
        thread::sleep(next.saturating_duration_since(Instant::now()));
    };
    let silence = |feed: &mut dyn FnMut(&[f32]), seconds: f64, ready: &dyn Fn() -> bool| {
        for _ in 0..(seconds * 50.0) as usize {
            if ready() {
                return;
            }
            feed(&[]);
        }
    };
    silence(&mut feed, 1.5, &|| false);
    for (i, clip) in clips.iter().enumerate() {
        let before = state.sentences.load(Relaxed);
        clip.sound.chunks(320).for_each(&mut feed);
        // the next one comes over the answer, or after it
        if clips.get(i + 1).is_some_and(|next| next.over) {
            silence(&mut feed, 20.0, &|| state.playing.load(Relaxed));
            silence(&mut feed, 1.2, &|| false);
        } else {
            silence(&mut feed, 5.0, &|| state.sentences.load(Relaxed) > before);
            // quiet for 2 s, not only between two pieces of the same turn
            let busy = std::cell::Cell::new(Instant::now());
            silence(&mut feed, 60.0, &|| {
                if state.answering.load(Relaxed) {
                    busy.set(Instant::now());
                }
                busy.get().elapsed() > Duration::from_secs(2)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_and_words() {
        let read = |line: &str| options(line.split(' ').map(String::from));
        let all = read("speak --lang pt -v hello -- --mute").unwrap();
        assert_eq!(
            (all.words, all.lang, all.verbose, all.mute),
            (vec!["speak".into(), "hello".into(), "--mute".into()], Some("pt".into()), true, false)
        );
        assert_eq!(read("--acp x").unwrap().harness, Some(("x".into(), true)));
        assert!(read("listen -").is_ok());
        for wrong in ["--lang xx", "--pause 0", "--pause x", "--voice", "--nope"] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
    }
}
