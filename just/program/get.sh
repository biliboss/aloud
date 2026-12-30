#!/bin/sh
# get.sh: TinyASR (Apache-2.0) at one commit, its source and one model of 37 MB, which the build puts inside the program
set -eu
cd "$(dirname "$0")/../.."
commit=c2e03f26442ab2e4b9e14c3919a85eede2f86d84
if [ "$(git -C vendor/tinyasr rev-parse HEAD 2>/dev/null)" != $commit ]; then
    rm -rf vendor/tinyasr
    git clone -q --filter=blob:none --no-checkout --depth 1 https://github.com/dkaraush/tinyasr.git vendor/tinyasr
    git -C vendor/tinyasr sparse-checkout set --no-cone /Cargo.toml /LICENSE /README.md /src/ \
        /models/en-es-it-pt.tzf.gz /models/silero_vad.onnx.gz
    git -C vendor/tinyasr fetch -q --depth 1 --filter=blob:none origin $commit
    git -C vendor/tinyasr checkout -q $commit
fi
mkdir -p models
for file in en-es-it-pt.tzf silero_vad.onnx; do
    [ -f models/$file ] || { gunzip -c vendor/tinyasr/models/$file.gz >models/$file.part; mv models/$file.part models/$file; }
done
