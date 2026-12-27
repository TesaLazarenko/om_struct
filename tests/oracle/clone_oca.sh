#!/bin/sh
# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
# Clones the 19.0 branch of every OCA repository into .sources/oca/19.0 (about 1.2 GB). Run from the project root.
set -eu
mkdir -p .sources/oca/19.0 && cd .sources/oca/19.0
for page in 1 2 3 4 5; do
    curl -fsS "https://api.github.com/orgs/OCA/repos?per_page=100&type=public&page=$page"
done | grep -oE '"full_name": *"OCA/[^"]+"' | cut -d/ -f2 | tr -d '"' | sort -u | grep -vxE 'OCB|OpenUpgrade' |
    GIT_TERMINAL_PROMPT=0 xargs -P 10 -I{} sh -c '[ -d {} ] || git clone -q --depth 1 --branch 19.0 https://github.com/OCA/{}.git {} 2>/dev/null || true'
