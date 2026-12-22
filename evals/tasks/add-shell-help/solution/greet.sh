#!/bin/sh
case "$1" in
  --help) echo "Usage: greet.sh NAME"; exit 0 ;;
  "") echo "a name is needed" >&2; exit 2 ;;
esac
echo "Hello, $1"
