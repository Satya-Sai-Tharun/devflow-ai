set -e
printf 'a\n' > 'two words.txt'
printf 'a\nb\nc\n' > 'x*y.txt' 2>/dev/null || printf 'a\nb\nc\n' > 'other file.txt'
[ "$(sh count.sh 'two words.txt')" = 1 ]
for f in *file.txt 'x*y.txt'; do
  [ -f "$f" ] && [ "$(sh count.sh "$f")" = 3 ]
  break
done
