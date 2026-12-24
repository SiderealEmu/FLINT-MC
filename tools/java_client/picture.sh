#!/bin/bash
# What the client on a display shows: picture.sh DISPLAY FILE.png
raw=$(mktemp --suffix=.png); DISPLAY=:$1 import -window root "$raw"; convert "$raw" -crop 854x480+85+60 +repage "$2"; rm "$raw"
