#!/bin/sh
# The finished programs, without the folders of this computer in them.
# Cargo's own way to do that (trim-paths) is not stable yet.
set -e
cd "$(dirname "$0")/.."
here=$(pwd -W 2>/dev/null || pwd)
crates=${CARGO_HOME:-$HOME/.cargo}
home=$HOME
if command -v cygpath >/dev/null; then
    here=$(cygpath -w "$here"); crates=$(cygpath -w "$crates"); home=$(cygpath -w "$home")
fi
mark=$(printf '\037')
# The last one that fits is taken.
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$home=home${mark}--remap-path-prefix=$crates=cargo${mark}--remap-path-prefix=$here=latticewright"
cargo build --release
