#!/bin/sh
# Encodes the frames rendered by `cargo test -p rustman demo -- --ignored` into docs/demo.gif.
set -eu
cd "$(dirname "$0")/.."
ffmpeg -y -f concat -safe 0 -i target/demo/frames.txt \
    -vf "scale=960:-1:flags=lanczos,split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=5" \
    -loop 0 docs/demo.gif
