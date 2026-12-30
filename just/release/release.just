# what Homebrew installs: dist/aloud-VERSION-arm64.tar.gz and its formula, dist/aloud.rb, with the text in dist/notes.md. Publishes nothing
release: test build
    sh just/release/release.sh

# installs dist/aloud.rb with brew from a tap that lives only in the test, checks it, and takes it all away
release-check: release
    sh just/release/check.sh
