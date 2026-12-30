#!/bin/sh
# test.sh: changelog.sh with made-up changelogs and local repositories, the good case and each refusal. No network.
set -eu
cd "$(dirname "$0")/../.."
app=$PWD
work=$(mktemp -d "${TMPDIR:-/tmp}/changelog-test.XXXXXX")
trap 'rm -rf "$work"' EXIT
# not the settings of this person: they may sign commits or run hooks
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_AUTHOR_NAME=test GIT_COMMITTER_NAME=test
cd "$work"
count=0
run() { sh "$app/just/changelog/changelog.sh" "$@"; }
wrong() { echo "FAILED: $1"; cat "$work/out"; exit 1; }
# yes TEXT COMMAND: it works and says TEXT. no TEXT COMMAND: it refuses and says TEXT
yes() { text=$1; shift; "$@" >"$work/out" 2>&1 || wrong "$*"; grep -qF -- "$text" "$work/out" || wrong "$* did not say: $text"; count=$((count + 1)); }
no() { text=$1; shift; ! "$@" >"$work/out" 2>&1 || wrong "$* was not refused"; grep -qF -- "$text" "$work/out" || wrong "$* did not say: $text"; count=$((count + 1)); }
same() { printf '%s\n' "$2" >"$work/out"; [ "$1" = "$2" ] || wrong "expected: $1"; count=$((count + 1)); }

good() {
    printf '[package]\nname = "aloud"\nversion = "0.2.0"\nrepository = "https://example.com/a"\n\n[dependencies]\nx = { version = "9" }\n' >Cargo.toml
    printf '[[package]]\nname = "aaa"\nversion = "0.2.0"\n\n[[package]]\nname = "aloud"\nversion = "0.2.0"\n\n[[package]]\nname = "zzz"\nversion = "0.2.0"\n' >Cargo.lock
    cat >CHANGELOG.md <<'END'
# Changelog

## [0.2.0] - 2026-02-03

The second.

### A theme

- One.
- Two.

## [0.1.0] - 2026-01-02

The first.

- Zero.

[0.2.0]: https://example.com/2
[0.1.0]: https://example.com/1
END
}
# bad TEXT SED: the good changelog changed by SED is refused with TEXT
bad() { good; sed "$2" CHANGELOG.md >x; mv x CHANGELOG.md; no "$1" run check; }

good
yes 'newest version is 0.2.0' run check
bad 'CHANGELOG.md:3: a title is' '3s/0.2.0/0.2/'
bad 'CHANGELOG.md:3: a title is' '3s/0.2.0/0.02.0/'
bad 'CHANGELOG.md:3: a title is' '3s/ - .*//'
bad 'CHANGELOG.md:3: a title is' '3s/2026-02-03/2026-13-03/'
bad 'CHANGELOG.md:12: only the newest' '12s/2026-01-02/Unreleased/'
bad 'CHANGELOG.md:12: 0.2.0 is there twice, first at line 3' '12s/0.1.0/0.2.0/'
bad 'CHANGELOG.md:12: 0.10.0 is newer than 0.2.0' 's/0\.1\.0/0.10.0/'
bad 'CHANGELOG.md:3: this version needs a one-line summary' 5d
bad 'CHANGELOG.md:6: the summary is one line' '6s/^/And more./'
bad 'CHANGELOG.md:12: this version needs at least one item' 16d
bad 'CHANGELOG.md:12: 0.1.0 has no link' 19d
bad 'CHANGELOG.md:19: a link is' '19s/: .*/:/'
bad 'CHANGELOG.md:19: a link to 0.1.1' '19s/0.1.0/0.1.1/'
bad 'CHANGELOG.md:18: the links go at the end' '18s/.*/More./
17s/.*/[0.2.0]: https:\/\/example.com\/2/'
bad 'CHANGELOG.md:1: no version here' '2,$d'
good; sed 's/^version = "0.2.0"/version = "0.3.0"/' Cargo.toml >x; mv x Cargo.toml
no 'CHANGELOG.md:3: the newest version is 0.2.0, but Cargo.toml says 0.3.0' run check
good; sed '7s/0.2.0/0.1.0/' Cargo.lock >x; mv x Cargo.lock
no 'Cargo.lock says 0.1.0' run check

good
same 'The first.

- Zero.' "$(run notes 0.1.0)"
same 'The second.

### A theme

- One.
- Two.' "$(run notes 0.2.0)"
no 'no text for version 0.3.0' run notes 0.3.0
no 'no text for version 0.2' run notes 0.2

no 'has its date already' run date
no '0.2.0 is not newer than 0.2.0' run new 0.2.0
no '0.1.9 is not newer than 0.2.0' run new 0.1.9
no 'a version is X.Y.Z' run new 1.0
cp Cargo.toml toml; cp Cargo.lock lock
yes '0.10.0 is at the top' run new 0.10.0
same '3c3
< version = "0.2.0"
---
> version = "0.10.0"' "$(diff toml Cargo.toml || true)"
same '7c7
< version = "0.2.0"
---
> version = "0.10.0"' "$(diff lock Cargo.lock || true)"
same '[0.10.0]: https://example.com/a/releases/tag/v0.10.0' "$(grep '^\[0.10' CHANGELOG.md)"
no 'CHANGELOG.md:3: this version needs a one-line summary' run check
sed '4s/.*/\
The tenth.\
\
- Ten.\
/' CHANGELOG.md >x; mv x CHANGELOG.md
yes 'newest version is 0.10.0' run check
no '0.10.0 is still Unreleased' run new 0.11.0
yes 'comes out today' run date
same "## [0.10.0] - $(date +%F)" "$(sed -n 3p CHANGELOG.md)"
yes 'newest version is 0.10.0' run check

# main SUBJECT...: a repository with one commit for each
main() {
    rm -rf repo; git init -qb main repo
    for subject; do git -C repo -c user.email=t@example.com commit -q --allow-empty -m "$subject"; done
}
start='Aloud: start of the repository'
main "$start"
yes '0.1.0 is still waiting' run commits repo
main "$start" 'Aloud 0.1.0' 'Aloud 0.2.0'
yes '2 of the 3 versions' run commits repo
yes '0.10.0 is still waiting' run commits repo
main "$start" 'Aloud 0.1.0' 'Aloud 0.2.0' 'Aloud 0.10.0'
yes '3 of the 3 versions' run commits repo
main "$start" 'Aloud 0.1.0' 'Aloud 0.2.0' 'Aloud 0.10.0' 'Aloud 0.11.0'
no 'one commit too many' run commits repo
main "$start" 'Aloud 0.2.0'
no 'the next version is "Aloud 0.1.0"' run commits repo
main "$start" 'Aloud 0.1.0' 'Fix a word' 'Aloud 0.2.0'
no 'is "Fix a word"' run commits repo
main "$start" 'Aloud 0.1.0 (#1)'
no 'is "Aloud 0.1.0 (#1)"' run commits repo
main 'Aloud 0.1.0'
no 'the first commit' run commits repo
no 'does not exist' run commits nowhere

# the mirror itself, with a local repository in place of GitHub; that script is not in the mirror
if [ -f "$app/just/mirror/mirror.sh" ]; then
    main "$start"
    good
    mkdir -p app/just/mirror app/just/changelog
    sed "s|https://github.com/biliboss/aloud.git|$work/repo|" "$app/just/mirror/mirror.sh" >app/just/mirror/mirror.sh
    ! grep -q 'clone.*github' app/just/mirror/mirror.sh || { echo 'FAILED: the copy of mirror.sh still points to GitHub'; exit 1; }
    cp "$app/just/changelog/changelog.sh" app/just/changelog/
    mkdir app/just/agents; cp "$app/just/agents/check.pl" app/just/agents/
    echo '[a](CHANGELOG.md) [b](Cargo.toml) [c](Cargo.lock) [changelog](just/changelog/) [agents](just/agents/)' >app/AGENTS.md
    cp Cargo.toml Cargo.lock app/
    sed 5d CHANGELOG.md >app/CHANGELOG.md
    git init -qb main app
    save() { git -C app add -A; git -C app -c user.email=t@example.com commit -qm test; }
    save
    no 'needs a one-line summary' sh app/just/mirror/mirror.sh 0.2 'a change'
    same main "$(git -C repo branch --format='%(refname:short)')"
    cp CHANGELOG.md app/; save
    yes 'a change' sh app/just/mirror/mirror.sh 0.2 'a change'
    same 'a change' "$(git -C repo log -1 --format=%s 0.2)"
fi
echo "changelog: $count checks passed"
