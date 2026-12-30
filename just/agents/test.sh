#!/bin/sh
# test.sh: check.pl accepts a good map and refuses each bad one, in a temporary folder.
set -eu
check=$(cd "$(dirname "$0")" && pwd)/check.pl
work=$(mktemp -d "${TMPDIR:-/tmp}/agents.XXXXXX")
trap 'rm -rf "$work"' EXIT
cd "$work" && git init -q . && mkdir -p src/deep docs
echo '[docs](docs/a.md) [src](src/) [web](https://example.com) `[no](code.md)`' > AGENTS.md
echo '[b](b.md) [up](../AGENTS.md#top)' > docs/a.md; echo b > docs/b.md; echo m > src/m.rs
good() { perl "$check" >/dev/null || { echo "test.sh: refused: $1" >&2; exit 1; }; }
bad() { if said=$(perl "$check" 2>&1); then echo "test.sh: accepted: $1" >&2; exit 1; fi
    case $said in *"$2"*) ;; *) echo "test.sh: $1: it said: $said" >&2; exit 1 ;; esac; }
good 'two levels'
echo x > src/deep/x.rs; bad 'a folder that nobody names' 'src/deep/x.rs: no link'; rm src/deep/x.rs
echo '[c](c.md)' > docs/b.md; echo c > docs/c.md; bad 'three levels' 'docs/c.md: 3 links'; rm docs/c.md
bad 'a broken link' 'docs/b.md:1: the link to c.md'; echo '[out](../../x)' > docs/b.md; bad 'a link that leaves' 'leads to no file'
echo b > docs/b.md; good 'again'
echo 'agents-check: 6 cases passed'
