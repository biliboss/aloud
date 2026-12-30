# only in bili-mono, where Aloud lives
import? 'just/mirror/mirror.just'

export MACOSX_DEPLOYMENT_TARGET := "14.0"
# no folder of whoever built it inside the program
export RUSTFLAGS := "--remap-path-prefix=" + env("HOME") + "=/build"

# the program, alone in one file: target/release/aloud
build: get
    cargo build --release

test: get
    cargo test

# the source and the model of TinyASR, once
get:
    sh get.sh

# every way to use it, with files in place of the microphone and no sound. Needs `claude` for one part
rehearse: build
    sh rehearse.sh

# copies it to ~/.local/bin, and its skill to where the agents of this Mac look
install: build
    mkdir -p ~/.local/bin ~/.agents/skills/aloud
    install -m 755 target/release/aloud ~/.local/bin/aloud
    ~/.local/bin/aloud skill > ~/.agents/skills/aloud/SKILL.md
    mkdir -p ~/.claude/skills && ln -sfn ~/.agents/skills/aloud ~/.claude/skills/aloud
