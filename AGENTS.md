# aloud: for agents

What it does, its numbers and its limits: [README.md](README.md).

## Never

- **Never open the microphone without the yes of the person for that run:** plain `aloud`, `serve`, `--harness`, `--acp`, and `listen` with no file.
  `just test`, `just rehearse` and `--from FILE --mute` open none and make no sound.
- Never publish a release, a site or a formula by yourself. `just release` and `just site` only make files in `dist/`.
- Never change a number on the page or in the README without a new measurement.

## The map

Every file is at most 2 links from here: `just agents-check` proves it. A new file in a folder below needs nothing; a new folder needs its line.

| Where | What |
|---|---|
| [src](src/) | the program, below |
| [dictionary](dictionary/) | what is always heard wrong, in YAML, a file for each subject. A new mistake is one line there |
| [skills/aloud](skills/aloud/) | how an agent talks with the person; `aloud skill` prints it. Change it with the options |
| [skills/install-aloud](skills/install-aloud/) | how an agent installs it; the site gives it at `/skill` |
| [site](site/) | the landing page, 1880 px wide, with its rules for phones at the end |
| [just/program](just/program/) | build, test, install, and what the Mac needs |
| [just/changelog](just/changelog/) | keeps the form of [CHANGELOG.md](CHANGELOG.md), and starts and dates a version |
| [just/release](just/release/) | the archive and the Homebrew formula, and their test in a local tap |
| [just/site](just/site/) | the folder for GitHub Pages |
| [just/agents](just/agents/) | the check of this map |
| [justfile](justfile) | only imports `just/`; `just` lists every recipe |
| [Cargo.toml](Cargo.toml), [Cargo.lock](Cargo.lock), [rustfmt.toml](rustfmt.toml), [.gitignore](.gitignore) | settings |

In `src/`:

| File | What |
|---|---|
| [main.rs](src/main.rs) | the commands, the options and the loop that joins all the rest |
| [talk.rs](src/talk.rs) | whose turn it is: every rule, with no sound, network or clock. A new rule goes there, with its test |
| [turns.rs](src/turns.rs) | `serve` and `turn` over a socket, and the line of agents |
| [remote.rs](src/remote.rs), [remote.py](src/remote.py) | `remote`: agents on a server, through ssh. The Python is the `aloud` that goes there, with the protocol of `turns.rs`: change both |
| [ears.rs](src/ears.rs) | finds the voice and writes the words |
| [words.rs](src/words.rs) | corrects what is always heard wrong, with the dictionary |
| [sound.rs](src/sound.rs), [resample.rs](src/resample.rs) | the microphone, the speaker and the voices of macOS |
| [harness.rs](src/harness.rs) | the program that answers. A new protocol is one more `Speech`, with its lines in `meaning` and its case in the fake program of the tests |
| [cutter.rs](src/cutter.rs) | text in pieces, sentences out |

## Rules

- Everything is in English, also what it says on the screen.
- It stays one file: models go in with `include_bytes!`. TinyASR comes from `just/program/get.sh` at one commit, which must be after 2026-12-29:
  before that it was GPL-3.0, and the crate on crates.io (0.1.0) still is.
- What changes for who uses it goes in the changelog in the same commit, under a title by theme. What comes next: [ROADMAP.md](ROADMAP.md).
- Before you finish: `just check`.

## Mistakes made

- A line on stdin was lost when it came while the person spoke: it now waits for them to finish.
- The first answer took 2 to 6 s: the voice loads at its first use. It now says "Ok." to nobody when it opens.
- An agent spent two steps for each turn (read stdout, write stdin): `aloud turn` is one. It waits 5 s for `serve`, which may be opening.
- Two agents took the turns of each other: `serve` keeps the first one and puts the others in line. An agent is the first process above `aloud turn` that is not a shell.
- The `monitor` tool of pi stopped waking the agent after 8 sentences: the skill sends them through `orca agent send --now`, which has no such limit.
- Homebrew read the version 64 in `arm64`, the name of the archive: the formula says its version.
