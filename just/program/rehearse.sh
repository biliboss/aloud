#!/bin/sh
# rehearse.sh: aloud alone in an empty folder, with voices of macOS in place of the microphone and no sound.
# HARNESS="claude --model haiku" also tries that one; ACP="..." an agent of ACP.
set -eu
program=$(cd "$(dirname "$0")/../.." && pwd)/target/release/aloud
work=$(mktemp -d "${TMPDIR:-/tmp}/aloud.XXXXXX")
trap 'rm -rf "$work"' EXIT
cp "$program" "$work/aloud"
cd "$work"
clip() { say -v "$1" -o "$2.wav" --data-format=LEI16@22050 "$3"; }
clip Samantha 1 "What is the capital of France?"
clip Samantha 2 "Wait, stop. What is the capital of Peru?"
clip Samantha 3 "Thank you, that is all."
clip Luciana pt "Bom dia. Hoje eu preciso ligar para o cliente."
part() { printf '\n== %s\n' "$1"; }

part "listen to files"
./aloud listen 1.wav --lang en
./aloud listen - --lang pt <pt.wav
part "speak a stream"
{ echo "One."; sleep 1; echo "Two, and the end."; } | ./aloud speak --mute --lang en -v
part "input and output: what it hears, while it is told to speak"
{ sleep 4; echo "This is a long sentence that somebody will surely interrupt before I have the time to end it, because it goes on and on, and on."; sleep 14; } |
    ./aloud --lang en --mute -v --from 1.wav --from +2.wav
part "any command"
./aloud --lang en --mute -v --harness 'sed -n "s/^User: /You said /p" | tail -1' --from 1.wav --from 3.wav
[ -z "${HARNESS:-}" ] || { part "$HARNESS"; ./aloud --lang en --mute -v --harness "$HARNESS" --from 1.wav --from +2.wav --from 3.wav; }
[ -z "${ACP:-}" ] || { part "$ACP"; ./aloud --lang en --mute -v --acp "$ACP" --from 1.wav --from +2.wav --from 3.wav; }
