#!/bin/sh
# site.sh: dist/site: the page, and skills/install-aloud at /skill (a page) and /skill.md (the plain file).
set -eu
cd "$(dirname "$0")/../.."
rm -rf dist/site && mkdir -p dist/site
cp site/index.html dist/site/
# GitHub Pages gives the files as they are, and does not make a page of skill.md
touch dist/site/.nojekyll
cp skills/install-aloud/SKILL.md dist/site/skill.md
{
    echo '<!doctype html><meta charset="utf-8"><title>Install Aloud: a skill for your agent</title><pre style="white-space:pre-wrap">'
    sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' skills/install-aloud/SKILL.md
    echo '</pre>'
} > dist/site/skill.html
ls dist/site
