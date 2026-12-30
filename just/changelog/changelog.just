# CHANGELOG.md keeps its form, and its newest version is the one of Cargo.toml
changelog-check:
    @sh just/changelog/changelog.sh check

# the text of one version, for a GitHub release or a pull request
changelog-notes version:
    @sh just/changelog/changelog.sh notes '{{version}}'

# starts the next version at the top, and sets it in Cargo.toml and Cargo.lock
changelog-new version:
    @sh just/changelog/changelog.sh new '{{version}}'

# the newest version comes out today: the date in place of "Unreleased"
changelog-date:
    @sh just/changelog/changelog.sh date

# tests of these recipes, in a temporary folder and with no network
changelog-test:
    @sh just/changelog/test.sh
