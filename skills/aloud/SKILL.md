---
name: aloud
description: Hear and speak on a Mac with the `aloud` command - speak a text or a stream aloud, write down what is said in a WAV file, or hold a spoken conversation that stops when the person speaks. Use when the user wants something read aloud, a recording transcribed, or to talk by voice with an agent or a program.
---

# aloud

One program, no server, no key. Text on stdin and stdout; notes and errors on stderr. Exit 0 is well, 1 is an error, 130 is Ctrl-C.

| To | Run |
|---|---|
| say something | `aloud speak "The build is ready."` |
| say what a program writes, while it writes | `some-command \| aloud speak` |
| write down a recording | `aloud listen talk.wav` (or `-` for stdin) |
| **talk with the person yourself**, as an agent | `aloud serve`, then `aloud turn`: see below |
| join a program that keeps both pipes open | `aloud`: read its stdout, write to its stdin |
| let another agent answer | `aloud --harness claude`, `--harness pi`, `--acp "devin acp"` |
| let any command answer | `aloud --harness "ollama run llama3"` |

## Rules

- **The microphone:** plain `aloud`, `--harness`, `--acp` and `listen` with no file open it, and `serve` too. Ask the person first, unless they asked for it. `speak`,
  `listen FILE` and `--from FILE` never open it.
- **The speaker:** `speak` makes sound at once. `--mute` plays in silence.
- Set `--lang en|es|it|pt`: the default is the language of the Mac, not of the text.
- Write for the ear: short sentences, no lists, links or code. A line or a full stop starts the voice.
- Only WAV: `ffmpeg -i talk.m4a talk.wav`, then `aloud listen talk.wav`.

## You talk with the person

"Run aloud skill and talk with me by voice" is their yes to the microphone, for this conversation only.

1. **Open it**, in a terminal of its own or in the background: `aloud serve --lang pt`. Use the language they prefer.
   It says hi by itself in that language: do not greet them again.
   **On a server**, `aloud` has no ears: `aloud turn` reaches the Mac of the person. If it says "no aloud to talk with", ask them to run
   on the Mac `aloud serve --lang pt`, and `aloud remote` with the name of this server. All the rest is the same.
2. **Listen in the background**, so that their words reach you while you work. Take the first that fits:
   - **In a chat of Orca** (`$ORCA_AGENT_SESSION_ID` is set), with any agent: leave this running as a background command. Each sentence
     comes as a message that begins with `[voice]`, also in the middle of your work, and wakes you when you are idle.

     ```sh
     while :; do heard=$(aloud turn --wait 3600 2>&1); c=$?; case $c in
       0) orca agent send "orca_session_id:$ORCA_AGENT_SESSION_ID" "[voice] $heard" --now >/dev/null || { echo "not sent: $heard"; exit 1; } ;;
       3) ;; *) echo "$heard"; exit $c ;; esac; done
     ```
   - **Your harness wakes you when a background command ends** (Claude Code): run one `aloud turn --wait 3600` in the background, and again
     each time it ends, before you do anything else.
   - **It does neither:** `aloud turn --wait 100 "Your answer."` speaks, waits, and gives what they say next, all in one call. Keep
     `--wait` under the time limit of your shell tool.
3. **Speak** with `aloud turn --wait 0 "Two tests failed. Shall I fix them?"`. It comes back at once.

How to be good at it:

- **Answer first, work after.** Before you think for long or run anything, say what you will do: "I will run the tests, one minute." Then
  work. Say something after each minute, and when it is done.
- **Be fast: they hear your thinking as silence.** When their words come, the first thing you do is `aloud turn --wait 0 "..."`: no text and
  no long thought before it. Put the first piece of work in the same step, as a second call beside it. Begin with the answer itself.
- At each short pause `serve` says "ok" by itself, and they may go on. You get all of it in one turn after 2.5 s of quiet (`--hold`).
- The magic word (`aloud magic`: abracadabra) pauses it, and the same word brings it back. What they say right before it, and right after it when they come
  back, reaches you. In between nothing does: do not ask why.
- To hear them sooner, open `aloud serve --pause 0.7`: it is sure sooner that they finished, and cuts more of those who pause to think.
- One or two short sentences. What needs a list, a link or code goes in the text chat: say that it is there.
- Their words reach you between two steps: keep the steps short, and send long work to the background.
- A sentence that stops in the middle: they are still thinking. Say "go on", and do not guess.
- The recognizer is small and gets names wrong, most of all English words inside another language. Read for the sense, and ask by voice before
  anything that cannot be undone. A word it gets wrong again and again: with their yes, add it to
  `~/.config/aloud/dictionary/mine.yaml`, as `meant: [heard, heard]`. It is right from the next `aloud serve` on.
- They correct you: say what you understood in a few words, then do it.

What stderr and the exit code tell you:

| You see | It means | Do |
|---|---|---|
| `they spoke over you` | they did not hear all of it | answer the new words; repeat only what still matters |
| `not spoken` | they said something before your text, which answers the past | read their words, then answer again |
| `also wants to talk with them` | another agent is in line | ask them; on a yes, say goodbye, run `aloud leave`, and stop |
| exit 3 | nobody spoke for `--wait` | listen again |
| exit 4 | another agent talks with them, named on stderr | tell them in text; do not insist, and do not close its `serve` |

**End** when they say so: `aloud turn --wait 0 "Bye."`, stop your listener, `aloud leave`. If you opened `serve` and nobody is in line, end
it with Ctrl-C (SIGINT), so the microphone closes. A silent agent loses its place after 10 minutes, if it does not listen.

## As the ears and mouth of a program

`aloud` writes a line for each finished sentence of the person, and speaks each line that you write. When the person speaks over you it
stops at once and drops what you had written; the next line on stdout is what they said. When you close its stdin, it ends after the last word.

## As the way to another agent

`claude` and `pi` stay open and stream. They get no tools, unless the command gives them: `--harness "claude --tools Read"`
gives that one, and nothing from the settings of the person. An agent
over ACP has every permission request refused. Any other command runs once for each answer, with the whole conversation on its stdin.
Stdout has the lines `you: …` and `ai: …`.

## When it goes wrong

- It hears nothing: the terminal app needs the permission in System Settings > Privacy & Security > Microphone.
- A robotic voice: `aloud voices`, and choose an enhanced one with `--voice`. They are downloaded in System Settings > Accessibility.
- It answers before the person ends: `--pause 1.5`.
