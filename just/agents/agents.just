# from AGENTS.md, every file of the project is at most 2 links away, and no link is broken
agents-check:
    @perl just/agents/check.pl

# tests of that check, in a temporary folder
agents-test:
    @sh just/agents/test.sh

# all that must pass before a commit: no microphone and no sound
check: agents-check agents-test changelog-check changelog-test test
