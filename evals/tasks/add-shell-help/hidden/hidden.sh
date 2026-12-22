[ "$(sh greet.sh Ada)" = "Hello, Ada" ] || exit 1
sh greet.sh --help | grep -q '^Usage:' || exit 1
out=$(sh greet.sh 2>/dev/null)
[ $? = 2 ] || exit 1
[ -z "$out" ] || exit 1
