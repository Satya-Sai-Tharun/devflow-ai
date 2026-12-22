#!/bin/sh
# Prints the number of lines in each file given.
for f in "$@"; do
  wc -l < "$f" | tr -d ' '
done
