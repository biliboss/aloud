# Roadmap

What comes next, in order and with no dates. What is done is in the [changelog](CHANGELOG.md). A version may change until it starts.

## Now: 0.1

In review: the first version. Before it is public:

- [ ] `brew install biliboss/tap/aloud` works for everybody
- [ ] The site is on GitHub Pages, with the skill of installation at `/skill`

## Next: 0.2, faster in Orca

Orca is where Aloud is tested most. In 52 spoken messages of real work, Orca delivered each sentence in about 0.1 s, and the wait was for the agent to end
the step it was in.

- [ ] One command joins Aloud to an Orca chat, in place of a shell loop, and joins again when `aloud serve` restarts
- [ ] A log of each turn, to see where the time goes: you finished, sent, read by the agent, answered, heard
- [ ] Fewer answers thrown away because you spoke again before them: it was 12 of 52
- [ ] It stops sooner when you cut in: 0.7 and 1.4 s in a live talk

## Later

- [ ] The same ease in Claude Code, Codex and other agents, each one tested
- [ ] Fewer wrong names, with a dictionary that learns from what you correct
- [ ] A test in a noisy room
- [ ] An Apple signature

Missing something? Open an issue.
