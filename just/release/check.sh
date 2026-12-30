#!/bin/sh
# check.sh: brew installs dist/aloud.rb from a tap made for the test, runs its test, and everything goes away at the end.
set -eu
cd "$(dirname "$0")/../.."
export HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_INSTALL_CLEANUP=1 HOMEBREW_NO_ENV_HINTS=1
tap=aloud-check/local
! brew list --formula aloud >/dev/null 2>&1 || { echo 'check.sh: brew has aloud installed already: not touched' >&2; exit 1; }
gone() { brew uninstall --formula aloud || true; brew untap "$tap" || true; }
trap gone EXIT
brew tap-new --no-git "$tap" >/dev/null
# the release is not on GitHub yet: the archive of this folder
sed "s|^  url .*|  url \"file://$PWD/$(ls dist/*.tar.gz)\"|" dist/aloud.rb > "$(brew --repository "$tap")/Formula/aloud.rb"
brew install --formula "$tap/aloud"
brew test "$tap/aloud"
"$(brew --prefix)/bin/aloud" --version
