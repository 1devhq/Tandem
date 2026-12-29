#!/bin/sh
test -t 0 && test -t 1 && test -t 2 || exit 12
/bin/stty -echo
name=${0##*/}
printf 'ready-%s\n' "$name"
while IFS= read -r line; do
    case "$line" in
        build-sample) printf 'Approve sample edit?\n'
            IFS= read -r approval
            if [ "$approval" = yes ]; then
                printf 'printf "%%s\\n" "$((6 * 7))"\n' > sample.sh &&
                /bin/sh -n sample.sh && [ "$(/bin/sh sample.sh)" = 42 ] && printf 'sample-tests-passed\n'
            fi ;;
        size) /bin/stty size ;;
        quit) exit 7 ;;
        *) printf 'received-%s-%s\n' "$name" "$line" ;;
    esac
done
