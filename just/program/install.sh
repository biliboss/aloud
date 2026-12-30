#!/bin/sh
# install.sh: the program in ~/.local/bin, and its skill where Claude Code and the other agents look.
set -eu
cd "$(dirname "$0")/../.."
mkdir -p ~/.local/bin ~/.agents/skills ~/.claude/skills
install -m 755 target/release/aloud ~/.local/bin/aloud
cp -R skills/aloud ~/.agents/skills/
# the two folders may be one
if ! [ ~/.claude/skills -ef ~/.agents/skills ]; then
    if [ -d ~/.claude/skills/aloud ] && ! [ -L ~/.claude/skills/aloud ]; then
        cp -R skills/aloud ~/.claude/skills/
    else
        ln -sfn ~/.agents/skills/aloud ~/.claude/skills/aloud
    fi
fi
