set -e
printf 'a\n' > 'two words.txt'
printf 'a\nb\nc\n' > 'three lines here.txt'
[ "$(sh count.sh 'two words.txt')" = 1 ]
[ "$(sh count.sh 'three lines here.txt')" = 3 ]
[ "$(sh count.sh 'two words.txt' 'three lines here.txt' | tr '\n' ' ')" = "1 3 " ]
