#!/bin/sh
# Makes a film of every folder of frames: encode.sh <frames> <films>
set -eu
mkdir -p "$2"
for list in "$1"/*/frames.ffconcat; do
  name=$(basename "$(dirname "$list")")
  ffmpeg -nostdin -loglevel error -y -f concat -i "$list" -vf "fps=30,scale=trunc(iw/2)*2:trunc(ih/2)*2" -c:v libx264 -preset slow -crf 24 -pix_fmt yuv420p -movflags +faststart "$2/$name.mp4"
  echo "$name: $(ffprobe -v error -show_entries format=duration -of csv=p=0 "$2/$name.mp4") s"
done
