#!/usr/bin/env bash
# Downloads the pinned engine sources and applies the Vertolis patches to them.
set -euo pipefail

CROSVM_REVISION=41ab0ff964c1daa28a8e81dcc6553d2e16dd7f0c
GFXSTREAM_REVISION=f88db696baccd22ecf9eec61b0669b2f20108007

cd "$(dirname "${BASH_SOURCE[0]}")"

checkout() {
    local url=$1 revision=$2 directory=$3
    if [ -e "$directory" ]; then
        echo "engine/$directory already exists, remove it to fetch it again" >&2
        exit 1
    fi
    git init -q "$directory"
    git -C "$directory" remote add origin "$url"
    git -C "$directory" fetch -q --depth 1 origin "$revision"
    git -C "$directory" -c advice.detachedHead=false checkout -q FETCH_HEAD
}

checkout https://chromium.googlesource.com/crosvm/crosvm "$CROSVM_REVISION" crosvm
git -C crosvm submodule update -q --init --depth 1 third_party/minijail third_party/perfetto
git -C crosvm apply --index "$PWD"/patches/crosvm/*.patch

checkout https://github.com/google/gfxstream "$GFXSTREAM_REVISION" gfxstream
git -C gfxstream apply --index "$PWD"/patches/gfxstream/*.patch
