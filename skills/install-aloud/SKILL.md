---
name: install-aloud
description: Install Aloud on a Mac, with Homebrew or from its source - check the system, Rust, just and git, build, and check the result. Use when the user wants to talk by voice with an agent and the `aloud` command is missing or old, or when its build fails.
---

# Install Aloud

Aloud gives an agent ears and a voice on this Mac. One file of 39 MB, no server, no key.

## 1. Can this Mac run it?

```sh
uname -sm                      # Darwin arm64
sw_vers -productVersion        # 14 or later
aloud --version                # it answers: installed already, go to 4
```

It runs only on Macs with Apple silicon. On another machine, say so and stop.

## 2. With Homebrew

`brew install biliboss/tap/aloud`. No `brew`, or the formula is not found? Build it from the source.

## 3. From the source

| It needs | Check | If it is missing |
|---|---|---|
| Apple's command line tools | `xcode-select -p` | `xcode-select --install`: the person confirms in a window |
| Rust 1.99 or later | `cargo --version` | `rustup update stable`, or https://rustup.rs |
| just | `just --version` | `brew install just`, or `cargo install just` |
| about 1 GB free | `df -h ~` | ask the person what may go |

In the cloned folder, `just doctor` checks all of this. Ask before you install any of it. Then:

```sh
git clone https://github.com/biliboss/aloud && cd aloud
just install
```

The first build brings the recognizer and its model from GitHub, and takes a minute or more. `just install` writes only `~/.local/bin/aloud`,
`~/.agents/skills/aloud` and a link in `~/.claude/skills`. If `aloud` is not found after that, `~/.local/bin` is not in their PATH: call it
by its whole path, and offer to add it.

## 4. Check, and begin

1. `aloud --version`, then `aloud speak "Aloud is ready."`: the person hears it.
2. Run `aloud skill`, read all of it and follow it. If they asked to talk by voice, begin now: that was their yes to the microphone.
   Tell them first that macOS gives the permission to the whole terminal app, so other programs in it could record too.
