export MACOSX_DEPLOYMENT_TARGET := "14.0"
# no folder of whoever built it inside the program
export RUSTFLAGS := "--remap-path-prefix=" + env("HOME") + "=/build"

# what this Mac needs to build Aloud, and the command for what is missing
doctor:
    @sh just/program/doctor.sh

# the program, alone in one file: target/release/aloud
build: get
    cargo build --release

# tests, with no microphone and no sound
test: get
    cargo test

# every way to use it, with files in place of the microphone and no sound. Needs `claude` for one part
rehearse: build
    sh just/program/rehearse.sh
    sh just/program/magic.sh

# puts the program in ~/.local/bin, and its skills where the agents of this Mac look
install: build
    mkdir -p ~/.local/bin ~/.agents/skills ~/.claude/skills
    install -m 755 target/release/aloud ~/.local/bin/aloud
    cp -R skills/aloud ~/.agents/skills/
    ln -sfn ~/.agents/skills/aloud ~/.claude/skills/aloud

# the source and the model of TinyASR, once
[private]
get:
    sh just/program/get.sh
