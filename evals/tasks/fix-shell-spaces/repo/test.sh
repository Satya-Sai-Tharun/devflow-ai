set -e
printf 'a\nb\n' > sample.txt
[ "$(sh count.sh sample.txt)" = 2 ]
rm sample.txt
