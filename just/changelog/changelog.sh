#!/bin/sh
# changelog.sh check | notes VERSION | new VERSION | date | commits REPOSITORY
# It works on the CHANGELOG.md, Cargo.toml and Cargo.lock of the current folder, so that the test can give it others.
# A version is X.Y.Z: "1.0.0-rc.1" is refused, because nothing here needs it.
set -eu
stop() { echo "changelog: $*" >&2; exit 1; }
cargo=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

check() {
    awk -v cargo="$cargo" '
    function fail(line, what) { print "CHANGELOG.md:" line ": " what; bad = 1 }
    function key(v, p) { split(v, p, "."); return p[1] * 1e10 + p[2] * 1e5 + p[3] }
    function finish() {
        if (!at) return
        if (!summary) fail(at, "this version needs a one-line summary under its title")
        if (!items) fail(at, "this version needs at least one item, \"- ...\"")
    }
    /^\[[^]]+\]:/ {
        name = substr($0, 2, index($0, "]") - 2)
        if ($0 !~ /\]: https?:\/\/[^ ]+$/) fail(NR, "a link is \"[X.Y.Z]: https://...\"")
        link[name] = NR
        links = 1
        next
    }
    links && NF && !told { fail(NR, "the links go at the end of the file, with nothing after them"); told = 1 }
    /^##([^#]|$)/ {
        finish()
        at = NR; summary = items = 0; want = 1; titles++
        if ($0 !~ /^## \[(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\] - ([0-9][0-9][0-9][0-9]-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])|Unreleased)$/) {
            fail(NR, "a title is \"## [X.Y.Z] - YYYY-MM-DD\", or \"Unreleased\" in place of the date")
            next
        }
        v = substr($2, 2, length($2) - 2)
        if ($4 == "Unreleased" && titles > 1) fail(NR, "only the newest version can be Unreleased")
        if (v in line) { fail(NR, v " is there twice, first at line " line[v]); next }
        if (n && key(v) > key(order[n])) fail(NR, v " is newer than " order[n] " above it: the newest goes first")
        order[++n] = v; line[v] = NR
        next
    }
    at && want && NF { want = 0; if ($0 !~ /^([-#*+>|]|```)/) summary = NR }
    summary && NR == summary + 1 && NF { fail(NR, "the summary is one line, with an empty line after it") }
    /^- +[^ ]/ { items++ }
    END {
        finish()
        if (!titles) fail(1, "no version here")
        for (i = 1; i <= n; i++) if (!(order[i] in link)) fail(line[order[i]], order[i] " has no link at the end of the file")
        for (v in link) if (!(v in line)) fail(link[v], "a link to " v ", which is no version here")
        if (n && order[1] != cargo) fail(line[order[1]], "the newest version is " order[1] ", but Cargo.toml says " cargo)
        exit bad
    }' CHANGELOG.md >&2 || exit 1
    # cargo would change it at the next build, after the commit
    lock=$(awk '/^name = /{ours = $3 == "\"aloud\""} ours && /^version = /{gsub(/"/, "", $3); print $3}' Cargo.lock)
    [ "$lock" = "$cargo" ] || stop "Cargo.lock says $lock, but Cargo.toml says $cargo"
}

# only after check: the first title is the newest
newest() { sed -n 's/^## \[\(.*\)\] - .*/\1/p' CHANGELOG.md | head -1; }
unreleased() { grep -q '^## .* - Unreleased$' CHANGELOG.md; }

# through a copy, so that an error in the middle leaves the file as it was; cat keeps its permissions
edit() { file=$1; shift; awk "$@" "$file" >"$work/new"; cat "$work/new" >"$file"; }

work=$(mktemp -d "${TMPDIR:-/tmp}/changelog.XXXXXX")
trap 'rm -rf "$work"' EXIT

case "${1:-} $#" in
'check 1')
    check
    echo "CHANGELOG.md is right: the newest version is $(newest)"
    ;;
'notes 2')
    text=$(awk -v title="## [$2] - " '/^##([^#]|$)/ {on = index($0, title) == 1; next} /^\[[^]]+\]:/ {on = 0} on && (NF || begun) {begun = 1; print}' CHANGELOG.md)
    [ -n "$text" ] || stop "no text for version $2 in CHANGELOG.md"
    printf '%s\n' "$text"
    ;;
'new 2')
    check
    old=$(newest)
    printf '%s\n' "$2" | grep -Eqx '(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}' || stop "a version is X.Y.Z, not \"$2\""
    ! unreleased || stop "$old is still Unreleased: write there, or date it first with \`just changelog-date\`"
    [ "$2" != "$old" ] && [ "$(printf '%s\n' "$old" "$2" | sort -V | tail -1)" = "$2" ] || stop "$2 is not newer than $old"
    url=$(sed -n 's/^repository = "\(.*\)"/\1/p' Cargo.toml)/releases/tag/v$2
    edit CHANGELOG.md -v v="$2" -v url="$url" '
        /^## / && !title {title = 1; print "## [" v "] - Unreleased\n"}
        /^\[[^]]+\]:/ && !link {link = 1; print "[" v "]: " url}
        {print}'
    edit Cargo.toml -v v="$2" '/^version = / && !done {done = 1; $0 = "version = \"" v "\""} {print}'
    edit Cargo.lock -v v="$2" '/^name = /{ours = $3 == "\"aloud\""} ours && /^version = /{$0 = "version = \"" v "\""} {print}'
    echo "$2 is at the top of CHANGELOG.md. Now write its summary and its items: changelog-check refuses it until then"
    ;;
'date 1')
    check
    unreleased || stop "$(newest) has its date already"
    edit CHANGELOG.md -v today="$(date +%F)" '/^## .* - Unreleased$/ {sub(/Unreleased$/, today)} {print}'
    echo "$(newest) comes out today, $(date +%F)"
    ;;
'commits 2')
    check
    git clone -q --bare --single-branch --branch main "$2" "$work/main.git"
    sed -n 's/^## \[\(.*\)\] - .*/\1/p' CHANGELOG.md | sort -V >"$work/versions"
    git -C "$work/main.git" log --reverse --topo-order --format='%h %s' main >"$work/commits"
    awk '
    function fail(what) { print "main: " what; bad = 1; exit }
    NR == FNR { version[++n] = $0; next }
    { id = $1; subject = substr($0, length(id) + 2); i = FNR - 1 }
    !i { if (subject != "Aloud: start of the repository") fail("the first commit, " id ", is \"" subject "\", not \"Aloud: start of the repository\""); next }
    i > n { fail(id " \"" subject "\" is one commit too many: CHANGELOG.md has no version for it") }
    subject != "Aloud " version[i] { fail(id " is \"" subject "\", but the next version is \"Aloud " version[i] "\"") }
    END {
        if (bad) exit 1
        print "main is right: " i " of the " n " versions of CHANGELOG.md, one commit for each"
        for (i++; i <= n; i++) print version[i] " is still waiting"
    }' "$work/versions" "$work/commits" >"$work/said" || { cat "$work/said" >&2; exit 1; }
    cat "$work/said"
    ;;
*) echo 'usage: changelog.sh check | notes VERSION | new VERSION | date | commits REPOSITORY' >&2; exit 2 ;;
esac
