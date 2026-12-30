# Aloud. `just` lists the recipes; each subject has its folder in just/, with its scripts beside it.

import 'just/program/program.just'
import 'just/agents/agents.just'
import 'just/changelog/changelog.just'
import 'just/release/release.just'
import 'just/site/site.just'
# only in bili-mono, where Aloud lives
import? 'just/mirror/mirror.just'

# this list
[private]
default:
    @just --justfile '{{justfile()}}' --list --unsorted
