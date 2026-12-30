# aloud

Voice in and out for any program: what you say goes to stdout, what comes on stdin is spoken, and it stops when you speak.
One file of 39 MB for a Mac with Apple silicon, macOS 14 or later. No server, no key: the recognizer is inside, the voices are of macOS.

```sh
brew install biliboss/tap/aloud
```

Then tell your agent: `Run aloud skill and talk with me by voice`. Or use it by hand:

```sh
aloud speak "The build is ready."           # say something
some-command | aloud speak                  # say it while it is written
aloud listen talk.wav                       # write down a recording
aloud                                       # both ways: your ears and mouth for any program
aloud --harness "claude --model haiku"      # talk with Claude Code, in stream
aloud --harness pi                          # with pi, in stream
aloud --acp "devin acp"                     # with any agent of the Agent Client Protocol, in stream
aloud --harness "ollama run llama3"         # with any command, run for each answer
aloud serve                                 # stays open, for an agent that already runs:
aloud turn "All tests passed."               #   it speaks this and gets what you say next, in one call
aloud leave                                 #   gives the place to the next agent: one talks, the others wait in line
aloud remote my-server                      # the agents of that server talk with you here, through ssh
aloud skill                                 # teaches an agent to use it
```

`aloud --help` has every option. Build: `just build`, then `target/release/aloud`.

## How a conversation goes

```mermaid
graph LR
    M[microphone, no echo] --> V[Silero: a voice?] --> A[TinyASR: words]
    A -->|stdout, or a harness| B[the program that answers]
    B -->|stdin, or a harness| S[a voice of macOS] --> P[speaker]
    V -->|you speak| P
```

- A pause of 160 ms already asks the harness; the answer waits in silence until it is sure that you finished. If you go on, it is thrown away.
  With a paid model, those thrown away cost too.
- Your first word stops the sound and the harness, which is told what you heard. "Yeah", "ok" and the like only lower the voice.
- A harness gets no tools unless its command gives them, and an ACP agent has every permission request refused.

## Numbers

2026-12-30, rehearsals with voices of macOS in place of the microphone, Apple M4, load 8 to 10, 3 answers each:

| From the end of your voice to its voice | |
|---|---|
| `claude --model haiku` | 1.0, 1.2, 1.5 s |
| `pi --model devin/swe-2-flash` | 0.9, 1.5, 1.8 s |
| `devin acp`, swe-2-flash-medium, 6 answers | 1.2 to 2.8 s |

`aloud turn` has your sentence about 20 ms after it is understood; then the agent takes its own time to think.

`aloud serve` with a live microphone: 190 MB of memory (215 at most), 22% of one core in silence, 36 to 68% while somebody speaks.

It stops at your first recognized word: 247 to 292 ms after you begin to speak with recorded voices, 657 and 1351 ms in a live talk. Its volume
goes down before that.

## Limits

- macOS gives the microphone permission to the terminal, not to aloud: after it, every program in that terminal could record.
- While `aloud serve` is open, any program of your own user can take the place of an agent and get your words. Other users cannot.
  With `aloud remote`, the same is true of the programs of your user on that server.
- English, Spanish, Italian and Portuguese. Only WAV files. Only Apple silicon was built.
- The default voices are plain; download an enhanced one in System Settings. The voices of Siri are closed to programs that are not of Apple.
- To give the file to other people it needs an Apple Developer signature, or macOS will block a downloaded copy.

## Versions

What each one brought: [CHANGELOG.md](CHANGELOG.md). What comes next: [ROADMAP.md](ROADMAP.md).

## Licence

[MIT](LICENSE). What is inside it keeps its own: [THIRD-PARTY.md](THIRD-PARTY.md).
