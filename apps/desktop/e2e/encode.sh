#!/bin/sh
# Makes a film of every folder of frames: encode.sh <frames> <films>
# The frames are JPEG (all 256 levels); a film has 16 to 235. Unsaid, dark films turn black.
set -eu
mkdir -p "$2"
for list in "$1"/*/frames.ffconcat; do
  name=$(basename "$(dirname "$list")")
  ffmpeg -nostdin -loglevel error -y -f concat -i "$list" -vf "fps=30,scale=trunc(iw/2)*2:trunc(ih/2)*2:in_range=full:out_range=limited:out_color_matrix=bt709" -c:v libx264 -preset slow -crf 24 -pix_fmt yuv420p -color_range tv -colorspace bt709 -color_primaries bt709 -color_trc bt709 -movflags +faststart "$2/$name.mp4"
  echo "$name: $(ffprobe -v error -show_entries format=duration -of csv=p=0 "$2/$name.mp4") s"
done
