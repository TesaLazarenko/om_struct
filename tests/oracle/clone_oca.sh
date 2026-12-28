#!/bin/sh
# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
# Clones the 19.0 branch of every OCA repository into .sources/oca/19.0 (about 1.2 GB). Run from the project root.
set -eu
mkdir -p .sources/oca/19.0 && cd .sources/oca/19.0
pages=$(for page in 1 2 3 4 5; do
    curl -fsS "https://api.github.com/orgs/OCA/repos?per_page=100&type=public&page=$page" || exit 1
done)
# A repository without the branch is left out; one that cannot be read fails the script.
echo "$pages" | grep -oE '"full_name": *"OCA/[^"]+"' | cut -d/ -f2 | tr -d '"' | sort -u |
    grep -vxE 'OCB|OpenUpgrade' | GIT_TERMINAL_PROMPT=0 xargs -P 10 -n 1 sh -c '
        [ -d "$1" ] && exit 0
        url=https://github.com/OCA/$1.git
        git ls-remote -q --exit-code --heads "$url" 19.0 >/dev/null
        case $? in
        2) exit 0 ;;
        0) git clone -q --depth 1 --branch 19.0 "$url" "$1" && exit 0 ;;
        esac
        echo "cannot clone $1" >&2
        exit 1' sh
