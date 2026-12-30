#!/bin/sh
# doctor.sh: what this Mac needs to build Aloud. It only reads; it ends with 1 when something is missing.
bad=0
check() { if eval "$2" >/dev/null 2>&1; then echo "ok       $1"; else echo "missing  $1: $3"; bad=1; fi; }
check "Mac with Apple silicon" '[ "$(uname -sm)" = "Darwin arm64" ]' "Aloud runs only there"
check "macOS 14 or later" '[ "$(sw_vers -productVersion | cut -d. -f1)" -ge 14 ]' "update macOS"
check "command line tools of Apple" 'xcode-select -p' "xcode-select --install"
check "git" 'git --version' "xcode-select --install"
check "Rust 1.99 or later" '[ "$(rustc --version | cut -d. -f2)" -ge 99 ]' "rustup update stable, or https://rustup.rs"
check "1 GB free" '[ "$(df -k . | awk "NR==2 {print \$4}")" -gt 1000000 ]' "make room"
exit $bad
