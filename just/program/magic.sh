#!/bin/sh
# magic.sh: the magic word with recorded voices and no sound: what is said before it in the same breath
# reaches the agent, what is said in the pause goes to nobody, and what comes with it at the return is heard.
set -eu
program=$(cd "$(dirname "$0")/../.." && pwd)/target/release/aloud
work=$(mktemp -d "/tmp/aloud.XXXXXX")
trap 'kill -INT $serve 2>/dev/null; sleep 1; cat "$work/log"; rm -rf "$work"' EXIT
export TMPDIR="$work"
cd "$work"
clip() { say -v Samantha -o "$1.wav" --data-format=LEI16@22050 "$2 [[slnc 5000]]"; }
clip 1 "How many tests passed?"
clip 2 "Please run them again, abracadabra."
clip 3 "Nobody may hear this."
clip 4 "Abracadabra, now you can go on."
"$program" serve --lang en --mute -v --from 1.wav --from 2.wav --from 3.wav --from 4.wav >log 2>&1 &
serve=$!
[ "$("$program" turn --wait 20)" = "How many tests passed?" ]
heard=$("$program" turn --wait 60 "Twenty six.")
echo "heard with the pause: $heard"
case $heard in *dabra*) exit 1 ;; *run*again*) ;; *) exit 1 ;; esac
heard=$("$program" turn --wait 60 "They pass.")
echo "heard after the pause: $heard"
case $heard in *obody*|*hear*|*dabra*) exit 1 ;; *go*on*) echo ok ;; *) exit 1 ;; esac
