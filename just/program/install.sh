#!/bin/sh
# install.sh: the program in ~/.local/bin, and its skill where Claude Code and the other agents look.
set -eu
cd "$(dirname "$0")/../.."
mkdir -p ~/.local/bin ~/.agents/skills ~/.claude/skills
install -m 755 target/release/aloud ~/.local/bin/aloud
# a link belongs to who made it, such as a repository of skills
if [ -L ~/.agents/skills/aloud ]; then
    echo "the skill stays as it is, a link to $(readlink ~/.agents/skills/aloud)"
else
    cp -R skills/aloud ~/.agents/skills/
fi
# the two folders may be one
if ! [ ~/.claude/skills -ef ~/.agents/skills ]; then
    if [ -d ~/.claude/skills/aloud ] && ! [ -L ~/.claude/skills/aloud ]; then
        cp -R skills/aloud ~/.claude/skills/
    else
        ln -sfn ~/.agents/skills/aloud ~/.claude/skills/aloud
    fi
fi
