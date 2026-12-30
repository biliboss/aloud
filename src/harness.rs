//! The program that answers. Some stay open and stream both ways (claude, pi, any agent that speaks ACP); any other
//! command runs once for each answer, with the conversation on its stdin.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::cutter::Cutter;
use crate::talk::{Message, Who};

#[derive(Debug, PartialEq)]
pub enum Thought {
    Sentence(String),
    Done,
    Failed(String),
    /// It closed: nobody will answer any more.
    Gone,
}

pub type Tell = Arc<dyn Fn(u64, Thought) + Send + Sync>;

pub fn rules(lang: &str) -> String {
    let lang = match lang {
        "pt" => "Brazilian Portuguese",
        "es" => "Spanish",
        "it" => "Italian",
        _ => "English",
    };
    format!(
        "This is a spoken conversation, in {lang}: what you write is read aloud. Answer as a person speaks, in one or \
         two short sentences, with no list, title, emoji or formatting. Say more only when asked. What the person says \
         comes from a speech recognizer and may have mistakes: if it makes no sense, ask."
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Speech {
    Claude,
    Pi,
    Acp,
}

pub enum Harness {
    /// Stays open.
    Stream(Child, Arc<Mutex<Stream>>),
    /// Runs for each answer.
    Each { command: String, rules: String, running: Mutex<Option<Child>>, tell: Tell },
}

pub struct Stream {
    /// To a thread that writes: a program that does not read its stdin must not hold us.
    input: Sender<Value>,
    speech: Speech,
    /// Of ACP.
    session: String,
    /// Goes before the first question, for a program that takes no system prompt.
    before: String,
    /// How long the history was at the last question. The same length again: it takes the place of that one.
    length: usize,
    /// The question it has, and if its answer is still wanted.
    asked: Option<(u64, bool)>,
    /// Waits for it to let go of the one before.
    next: Option<(u64, String)>,
}

impl Stream {
    fn send(&mut self, message: &Value) {
        // when it is closed, the reader has told
        let _ = self.input.send(message.clone());
    }

    fn ask(&mut self, turn: u64, text: &str) {
        self.asked = Some((turn, true));
        let text = std::mem::take(&mut self.before) + text;
        self.send(&match self.speech {
            Speech::Claude => {
                json!({"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": text}]}})
            }
            Speech::Pi => json!({"type": "prompt", "id": turn.to_string(), "message": text}),
            Speech::Acp => json!({"jsonrpc": "2.0", "id": turn, "method": "session/prompt",
                "params": {"sessionId": self.session, "prompt": [{"type": "text", "text": text}]}}),
        });
    }

    fn cancel(&mut self) {
        self.next = None;
        let Some((turn, wanted @ true)) = &mut self.asked else { return };
        *wanted = false;
        let message = match self.speech {
            Speech::Claude => {
                json!({"type": "control_request", "request_id": turn.to_string(), "request": {"subtype": "interrupt"}})
            }
            Speech::Pi => json!({"type": "abort"}),
            Speech::Acp => {
                json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": self.session}})
            }
        };
        self.send(&message);
    }
}

/// The last program that was started, for `kill`.
static GROUP: AtomicI32 = AtomicI32::new(0);

/// From a signal handler, when there is no time to end it well.
pub fn kill() {
    let group = GROUP.load(Relaxed);
    if group > 0 {
        // SAFETY: a signal to the group that `shell` made
        unsafe { libc::killpg(group, libc::SIGKILL) };
    }
}

/// `notes`: shows its stderr, which agents fill with logs. `sh` runs it, so that it may have arguments, pipes and quotes. `more` goes after what was written.
fn shell(command: &str, more: &[String], notes: bool) -> Result<Child> {
    let line = if more.is_empty() { command.to_string() } else { format!("{command} \"$@\"") };
    let child = Command::new("/bin/sh")
        .args(["-c", &line, "sh"])
        .args(more)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(if notes { Stdio::inherit() } else { Stdio::null() })
        // a group of its own, so that a stop reaches all of a pipe
        .process_group(0)
        .spawn()
        .with_context(|| format!("could not run {command}"))?;
    GROUP.store(child.id() as i32, Relaxed);
    Ok(child)
}

/// It asks, and after 300 ms it does not ask.
fn end(child: &mut Child) {
    let group = child.id() as i32;
    // SAFETY: a signal to the group that `shell` made, as below
    unsafe { libc::killpg(group, libc::SIGTERM) };
    for _ in 0..30 {
        if !matches!(child.try_wait(), Ok(None)) {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    if matches!(child.try_wait(), Ok(None)) {
        unsafe { libc::killpg(group, libc::SIGKILL) };
        let _ = child.wait();
    }
    let _ = GROUP.compare_exchange(group, 0, Relaxed, Relaxed);
}

/// What makes it a fast answer to a voice, unless the command says otherwise: no tools, no project files, and the rules.
fn arguments(speech: Speech, command: &str, rules: &str) -> Vec<String> {
    let has = |names: &[&str]| {
        command.split_whitespace().any(|word| names.contains(&word.split('=').next().unwrap_or(word)))
    };
    let mut out: Vec<&str> = Vec::new();
    match speech {
        Speech::Claude => {
            out.extend(["-p", "--input-format", "stream-json", "--output-format", "stream-json"]);
            out.extend(["--include-partial-messages", "--verbose", "--no-session-persistence"]);
            if !has(&["--tools", "--allowedTools", "--allowed-tools"]) {
                out.extend(["--tools", ""]);
            }
            // a tool that the command gives brings no other: the settings of the person would
            out.push("--strict-mcp-config");
            if !has(&["--setting-sources"]) {
                out.extend(["--setting-sources", ""]);
            }
            let prompt = ["--system-prompt", "--append-system-prompt"];
            out.extend(if has(&prompt) { [prompt[1], rules] } else { [prompt[0], rules] });
        }
        Speech::Pi => {
            out.extend(["--mode", "rpc", "--no-session", "-ns", "-np", "-nc", "--no-themes", "--no-mcp"]);
            if !has(&["--tools", "-t"]) {
                out.push("-nt");
            }
            if !has(&["--thinking"]) {
                out.extend(["--thinking", "low"]);
            }
            out.extend(["--system-prompt", rules]);
        }
        Speech::Acp => {}
    }
    out.into_iter().map(Into::into).collect()
}

impl Harness {
    /// `acp`: the command is an agent that speaks the Agent Client Protocol.
    pub fn open(command: &str, acp: bool, lang: &str, notes: bool, tell: Tell) -> Result<Self> {
        let rules = rules(lang);
        let name =
            command.split_whitespace().next().unwrap_or_default().rsplit('/').next().unwrap_or_default();
        let speech = match name {
            _ if acp => Speech::Acp,
            "claude" => Speech::Claude,
            "pi" => Speech::Pi,
            "" => bail!("--harness needs a command"),
            _ => return Ok(Self::Each { command: command.into(), rules, running: Mutex::new(None), tell }),
        };
        Self::stream(shell(command, &arguments(speech, command, &rules), notes)?, speech, &rules, tell)
    }

    fn stream(mut child: Child, speech: Speech, rules: &str, tell: Tell) -> Result<Self> {
        let mut input = child.stdin.take().context("no stdin")?;
        let mut output = BufReader::new(child.stdout.take().context("no stdout")?);
        let (mut session, mut before) = (String::new(), String::new());
        if speech == Speech::Acp {
            session = greet(&mut input, &mut output).inspect_err(|_| end(&mut child))?;
            before = format!("{rules}\n\n");
        }
        let (send, messages) = channel::<Value>();
        thread::spawn(move || messages.iter().try_for_each(|message| writeln!(input, "{message}")));
        let stream = Arc::new(Mutex::new(Stream {
            input: send,
            speech,
            session,
            before,
            length: 0,
            asked: None,
            next: None,
        }));
        let mine = stream.clone();
        thread::spawn(move || read(output, &mine, &tell));
        Ok(Self::Stream(child, stream))
    }

    /// Asks. The same question again, longer or changed, takes the place of the one before.
    pub fn ask(&self, turn: u64, history: &[Message]) {
        match self {
            Self::Stream(_, stream) => {
                let mut stream = stream.lock().unwrap();
                let again = std::mem::replace(&mut stream.length, history.len()) == history.len();
                let text = question(history, again);
                if stream.asked.is_some() {
                    stream.cancel();
                    stream.next = Some((turn, text));
                } else {
                    stream.ask(turn, &text);
                }
            }
            Self::Each { command, rules, running, tell } => {
                self.stop();
                match answer(command, &transcript(rules, history), turn, tell.clone()) {
                    Ok(child) => *running.lock().unwrap() = Some(child),
                    Err(error) => tell(turn, Thought::Failed(format!("{error:#}"))),
                }
            }
        }
    }

    /// Nobody waits for the answer any more.
    pub fn stop(&self) {
        match self {
            Self::Stream(_, stream) => stream.lock().unwrap().cancel(),
            Self::Each { running, .. } => {
                if let Some(mut child) = running.lock().unwrap().take() {
                    end(&mut child);
                }
            }
        }
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.stop();
        if let Self::Stream(child, _) = self {
            end(child);
        }
    }
}

/// It keeps the conversation, but not that it was cut: it believes that all it wrote was heard.
fn question(history: &[Message], again: bool) -> String {
    let Some((last, before)) = history.split_last() else { return String::new() };
    let mut text = String::new();
    if again {
        text += "(I had not finished: this takes the place of my last message, and I did not hear your answer to it.)\n";
    }
    if let Some(ai) = before.last().filter(|ai| ai.who == Who::Ai && ai.text.ends_with('—')) {
        text += &format!("(I interrupted you. I heard only: \"{}\")\n", ai.text.trim_end_matches([' ', '—']));
    }
    text + &last.text
}

/// All of it, for a program that remembers nothing.
fn transcript(rules: &str, history: &[Message]) -> String {
    let mut text = format!("{rules}\n\n");
    for message in history {
        let who = if message.who == Who::You { "User" } else { "Assistant" };
        text += &format!("{who}: {}\n", message.text);
    }
    text + "Assistant:"
}

fn answer(command: &str, text: &str, turn: u64, tell: Tell) -> Result<Child> {
    let mut child = shell(command, &[], true)?;
    let mut input = child.stdin.take().context("no stdin")?;
    let mut output = child.stdout.take().context("no stdout")?;
    let text = text.to_string();
    // a command that does not read all of it must not hold us
    thread::spawn(move || input.write_all(text.as_bytes()));
    thread::spawn(move || {
        let (mut cutter, mut bytes, mut some) = (Cutter::default(), Vec::new(), false);
        let mut buffer = [0; 4096];
        while let Ok(count @ 1..) = output.read(&mut buffer) {
            some = true;
            bytes.extend_from_slice(&buffer[..count]);
            let text = crate::cutter::text(&mut bytes);
            cutter.push(&text).into_iter().for_each(|text| tell(turn, Thought::Sentence(text)));
        }
        cutter.rest().into_iter().for_each(|text| tell(turn, Thought::Sentence(text)));
        tell(turn, if some { Thought::Done } else { Thought::Failed("the command wrote nothing".into()) });
    });
    Ok(child)
}

/// Opens a session of ACP, in this folder, in a mode that changes nothing when the agent has one.
fn greet(input: &mut ChildStdin, output: &mut BufReader<ChildStdout>) -> Result<String> {
    let mut call = |id: &str, params: Value| -> Result<Value> {
        writeln!(input, "{}", json!({"jsonrpc": "2.0", "id": id, "method": id, "params": params}))?;
        for line in output.by_ref().lines() {
            let Ok(mut value) = serde_json::from_str::<Value>(&line?) else { continue };
            if value["id"] == id && value["method"].is_null() {
                if !value["error"].is_null() {
                    bail!("the agent refused {id}: {}", value["error"]["message"]);
                }
                return Ok(value["result"].take());
            }
            if let Line::Reply(answer) = meaning(Speech::Acp, &value, None) {
                writeln!(input, "{answer}")?;
            }
        }
        bail!("the agent closed: does it speak ACP on stdio? -v shows what it said")
    };
    call("initialize", json!({"protocolVersion": 1, "clientCapabilities": {}}))?;
    let opened = call("session/new", json!({"cwd": std::env::current_dir()?, "mcpServers": []}))?;
    let session = opened["sessionId"].as_str().context("the agent opened no session")?.to_string();
    let modes = opened["modes"]["availableModes"].as_array().cloned().unwrap_or_default();
    if let Some(mode) =
        ["ask", "plan"].into_iter().find(|mode| modes.iter().any(|known| known["id"] == *mode))
    {
        call("session/set_mode", json!({"sessionId": session, "modeId": mode}))?;
    }
    Ok(session)
}

/// What one line of its output means to us.
#[derive(Debug, PartialEq)]
enum Line {
    Text(String),
    /// A sentence ends here, also with no full stop: it goes to use a tool.
    Break,
    /// The answer is over, with why when it failed.
    Over(Option<String>),
    /// It asks us something: this is the answer.
    Reply(Value),
    Other,
}

fn meaning(speech: Speech, line: &Value, turn: Option<u64>) -> Line {
    let text = |value: &Value| Line::Text(value.as_str().unwrap_or_default().into());
    let failed = |value: &Value| value.as_str().map(String::from);
    match (speech, line["type"].as_str().unwrap_or_default()) {
        (Speech::Claude, "stream_event") => {
            let event = &line["event"];
            match event["type"].as_str().unwrap_or_default() {
                "content_block_delta" if event["delta"]["type"] == "text_delta" => {
                    text(&event["delta"]["text"])
                }
                "content_block_stop" => Line::Break,
                _ => Line::Other,
            }
        }
        (Speech::Claude, "result") => {
            let why = failed(&line["result"]).or(failed(&line["subtype"]));
            Line::Over(why.filter(|_| line["is_error"] == true))
        }
        (Speech::Pi, "message_update") if line["assistantMessageEvent"]["type"] == "text_delta" => {
            text(&line["assistantMessageEvent"]["delta"])
        }
        (Speech::Pi, "tool_execution_start") => Line::Break,
        (Speech::Pi, "response") if line["command"] == "prompt" && line["success"] == false => {
            Line::Over(failed(&line["error"]))
        }
        // the last message says how it went; `agent_end` may still be tried again
        (Speech::Pi, "message_end") if line["message"]["errorMessage"].is_string() => Line::Break,
        (Speech::Pi, "agent_settled") => Line::Over(None),
        (Speech::Acp, _) => {
            let update = &line["params"]["update"];
            match (line["method"].as_str(), update["sessionUpdate"].as_str()) {
                (Some("session/update"), Some("agent_message_chunk")) => text(&update["content"]["text"]),
                (Some("session/update"), Some("tool_call")) => Line::Break,
                (Some("session/request_permission"), _) => {
                    // nobody sees what it would do: no
                    let options = line["params"]["options"].as_array().cloned().unwrap_or_default();
                    let no = options.iter().find(|option| option["kind"] == "reject_once");
                    let outcome = no.map_or(
                        json!({"outcome": "cancelled"}),
                        |no| json!({"outcome": "selected", "optionId": no["optionId"]}),
                    );
                    Line::Reply(json!({"jsonrpc": "2.0", "id": line["id"], "result": {"outcome": outcome}}))
                }
                (Some(_), _) if !line["id"].is_null() => Line::Reply(
                    json!({"jsonrpc": "2.0", "id": line["id"], "error": {"code": -32601, "message": "not here"}}),
                ),
                (None, _) if turn.is_some_and(|turn| line["id"] == turn) => {
                    Line::Over(failed(&line["error"]["message"]))
                }
                _ => Line::Other,
            }
        }
        _ => Line::Other,
    }
}

fn read(output: BufReader<ChildStdout>, stream: &Mutex<Stream>, tell: &Tell) {
    let mut cutter = Cutter::default();
    let mut failed: Option<String> = None;
    for line in output.lines().map_while(Result::ok) {
        let Ok(line) = serde_json::from_str::<Value>(&line) else { continue };
        let mut stream = stream.lock().unwrap();
        let wanted = stream.asked.and_then(|(turn, wanted)| wanted.then_some(turn));
        let mut thoughts = Vec::new();
        if let Some(why) = line["message"]["errorMessage"].as_str() {
            failed = Some(why.into());
        }
        match meaning(stream.speech, &line, stream.asked.map(|(turn, _)| turn)) {
            Line::Text(text) if wanted.is_some() => {
                failed = None;
                thoughts.extend(cutter.push(&text).into_iter().map(Thought::Sentence));
            }
            Line::Break if wanted.is_some() => thoughts.extend(cutter.rest().map(Thought::Sentence)),
            Line::Over(why) if stream.asked.is_some() => {
                thoughts.extend(std::mem::take(&mut cutter).rest().map(Thought::Sentence));
                thoughts.push(why.or(failed.take()).map_or(Thought::Done, Thought::Failed));
                stream.asked = None;
                if let Some((turn, text)) = stream.next.take() {
                    stream.ask(turn, &text);
                }
            }
            Line::Reply(answer) => stream.send(&answer),
            _ => {}
        }
        drop(stream);
        if let Some(turn) = wanted {
            thoughts.into_iter().for_each(|thought| tell(turn, thought));
        }
    }
    tell(0, Thought::Gone);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::Receiver;

    /// Speaks the three protocols. It says what it was asked; asked to "wait", it waits to be stopped.
    const FAKE: &str = r#"
import json, sys
kind = sys.argv[1]
def out(**v): print(json.dumps(v), flush=True)
def say(t):
    if kind == "claude": out(type="stream_event", event={"type": "content_block_delta", "delta": {"type": "text_delta", "text": t}})
    elif kind == "pi": out(type="message_update", assistantMessageEvent={"type": "text_delta", "delta": t})
    else: out(method="session/update", params={"update": {"sessionUpdate": "agent_message_chunk", "content": {"text": t}}})
def over(id, why=None):
    if kind == "claude": out(type="result", is_error=bool(why), result=why)
    elif kind == "pi":
        out(type="message_end", message={"role": "assistant", **({"errorMessage": why} if why else {})}); out(type="agent_settled")
    else: out(id=id, **({"error": {"message": why}} if why else {"result": {}}))
last = None
for line in sys.stdin:
    v = json.loads(line); m = v.get("method") or v["type"]
    if m in ("initialize", "session/set_mode"): out(id=v["id"], result={})
    elif m == "session/new":
        out(id="q", method="fs/read"); assert json.loads(sys.stdin.readline())["error"]
        out(id=v["id"], result={"sessionId": "s", "modes": {"availableModes": [{"id": "ask"}]}})
    elif m in ("control_request", "abort", "session/cancel"): say("Late. "); over(last)
    else:
        text = v["message"]["content"][0]["text"] if kind == "claude" else v["message"] if kind == "pi" else v["params"]["prompt"][0]["text"]
        last = v.get("id"); text = text.split("\n")[-1]
        if text == "wait": continue
        if text == "fail": over(last, "no credit"); continue
        for t in ["I heard ", text, "! End"]: say(t)
        over(last)
"#;

    fn you(text: &str) -> Vec<Message> {
        vec![Message { who: Who::You, text: text.into() }]
    }

    fn teller() -> (Tell, Receiver<String>) {
        let (send, receive) = channel();
        let tell = Arc::new(move |turn, thought| drop(send.send(format!("{turn} {thought:?}"))));
        (tell, receive)
    }

    fn hear(receive: &Receiver<String>, count: usize) -> Vec<String> {
        (0..count).map(|_| receive.recv_timeout(Duration::from_secs(5)).unwrap()).collect()
    }

    #[test]
    fn streams_answer_and_forget_what_was_cancelled() {
        for (name, speech) in [("claude", Speech::Claude), ("pi", Speech::Pi), ("acp", Speech::Acp)] {
            let (tell, receive) = teller();
            let child = shell("python3", &["-c".into(), FAKE.into(), name.into()], true).unwrap();
            let harness = Harness::stream(child, speech, "Rules.", tell).unwrap();
            harness.ask(1, &you("hi"));
            assert_eq!(
                hear(&receive, 3),
                ["1 Sentence(\"I heard hi!\")", "1 Sentence(\"End\")", "1 Done"],
                "{name}"
            );
            harness.ask(2, &you("wait"));
            harness.stop();
            harness.ask(4, &you("tea"));
            assert_eq!(
                hear(&receive, 3),
                ["4 Sentence(\"I heard tea!\")", "4 Sentence(\"End\")", "4 Done"],
                "{name}"
            );
            harness.ask(5, &you("fail"));
            assert_eq!(hear(&receive, 1), ["5 Failed(\"no credit\")"], "{name}");
        }
    }

    #[test]
    fn any_command_answers_and_can_be_stopped() {
        let (tell, receive) = teller();
        let harness = Harness::open("tail -2 | tr a-z A-Z", false, "en", true, tell).unwrap();
        harness.ask(1, &you("hello"));
        assert_eq!(hear(&receive, 4)[1..], ["1 Sentence(\"HELLO\")", "1 Sentence(\"ASSISTANT:\")", "1 Done"]);
        let (tell, receive) = teller();
        let slow = Harness::open("echo One.; sleep 30; echo Two.", false, "en", true, tell).unwrap();
        slow.ask(1, &you("x"));
        assert_eq!(hear(&receive, 1), ["1 Sentence(\"One.\")"]);
        let begin = std::time::Instant::now();
        slow.stop();
        assert!(begin.elapsed() < Duration::from_secs(2));
        let (tell, receive) = teller();
        let deaf = Harness::open("trap '' TERM; echo One.; sleep 30", false, "en", true, tell).unwrap();
        deaf.ask(1, &you("x"));
        assert_eq!(hear(&receive, 1), ["1 Sentence(\"One.\")"]);
        let begin = std::time::Instant::now();
        deaf.stop();
        assert!(begin.elapsed() < Duration::from_secs(2), "it did not want to end");
    }

    #[test]
    fn it_is_told_where_it_was_cut_and_what_to_forget() {
        let mut history = you("Hi");
        history.push(Message { who: Who::Ai, text: "All good with —".into() });
        history.extend(you("Stop."));
        assert_eq!(question(&history, false), "(I interrupted you. I heard only: \"All good with\")\nStop.");
        assert!(question(&history, true).starts_with("(I had not finished"));
        assert!(transcript("R", &history).ends_with("Assistant: All good with —\nUser: Stop.\nAssistant:"));
    }

    #[test]
    fn it_has_no_tools_unless_you_give_them() {
        let has = |command: &str, flag: &str| {
            arguments(Speech::Claude, command, "R").iter().any(|argument| argument == flag)
        };
        assert!(has("claude --model haiku", "--tools"));
        assert!(
            has("claude --tools Read", "--strict-mcp-config")
                && has("claude --tools Read", "--setting-sources")
        );
        assert!(!has("claude --tools Read", "--tools") && !has("claude --allowedTools=Read", "--tools"));
        let ask = json!({"id": 9, "method": "session/request_permission", "params": {"options": [
            {"optionId": "y", "kind": "allow_once"}, {"optionId": "n", "kind": "reject_once"}]}});
        let Line::Reply(answer) = meaning(Speech::Acp, &ask, None) else { panic!() };
        assert_eq!(answer["result"]["outcome"]["optionId"], "n");
    }
}
