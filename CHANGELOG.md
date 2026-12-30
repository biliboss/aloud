# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the versions follow [Semantic Versioning](https://semver.org).

## [0.1.0] - 2026-12-30

The first version: talk with your coding agent, on a Mac with Apple silicon.

### Talk with an agent

- `aloud skill` teaches any agent that runs commands to talk with you.
- Two skills in `skills/`: `aloud` to talk, `install-aloud` to install it and check what the Mac needs.
- `aloud serve` keeps the conversation open and says hi in your language. `aloud turn` speaks and brings back what you say.
- At a short pause it says "ok" at once and you can go on. After a long one the agent gets all you said, in one turn.
- A magic word, abracadabra, pauses it, and brings it back when you say it again. What you say right before it, or right after it when you
  come back, still reaches the agent. `aloud magic` changes it.
- One agent talks at a time. The others wait in line, and `aloud leave` gives the place.

### Best in Orca

- [Orca](https://orca.dev/) is where Aloud was tested most: Aloud itself was built by voice in its chats.
- What you say reaches the chat by itself, and wakes the agent when it is idle. If it works, it reads your words after the step it is in.

### From a server

- `aloud remote SERVER` lets the agents of a server talk with you on your Mac, through ssh and with no open port. It puts there a small `aloud`,
  with `turn`, `speak`, `leave` and the skill, and comes back when the connection falls.

### Take turns

- Your first recognized word stops it. A "yeah" or an "ok" only lowers its voice.
- What you say while the agent works is kept for its next turn.

### Hear names right

- A list inside corrects what the recognizer always gets wrong, before the agent reads it: "pool request" becomes "pull request".
- The list is in `dictionary/`, in YAML. Put your own words in `~/.config/aloud/dictionary/`, in the same form: they win.

### Use it with other programs

- `aloud speak` reads text aloud, and `aloud listen` writes down a recording or the microphone.
- `aloud` alone joins stdin and stdout to your voice.
- `--harness` lets Claude Code, pi or any command answer, and `--acp` an agent such as Devin.

### Private and light

- Speech is recognized and spoken on your Mac: no server and no key.
- One file of 39 MB, with everything inside. MIT licence.
- English, Spanish, Italian and Portuguese, with the voices of macOS.

### Build and release

- `just` lists the recipes. `just doctor` says what your Mac needs, `just install` builds and installs.
- `just release` makes the archive and the Homebrew formula, and `just site` the site.

### Known limits

- Names are often heard wrong.
- After you cut in, it took from 0.2 to 1.4 seconds to stop.
- An answer that comes after you spoke again is not spoken: the agent gets your new words instead.
- Not tested in a noisy room.
- `aloud remote` was tested with a Linux server and recorded voices, not yet in a live talk.

[0.1.0]: https://github.com/biliboss/aloud/releases/tag/v0.1.0
