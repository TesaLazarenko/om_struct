#!/bin/sh
# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
# Dumps the structure that the real Odoo builds and compares the library with it.
# usage: tests/oracle/run.sh DIR_WITH_ODOO_VERSIONS   (17.0, 18.0, 19.0 and 20.0 inside)
set -eu
sources=$(cd "$1" && pwd)
cd "$(dirname "$0")/../.."
sh tests/oracle/setup.sh "$sources"
dump() {
    # Odoo 20 lists time zones in the order of a set.
    PYTHONHASHSEED=0 "target/oracle/venv-$2/bin/python" tests/oracle/dump.py "$sources/$1" "target/oracle/$1" --jobs 4 2>/dev/null
}
dump 17.0 18.0 & first=$!
dump 18.0 18.0 & second=$!
dump 19.0 20.0 & third=$!
dump 20.0 20.0 & fourth=$!
for job in $first $second $third $fourth; do wait "$job"; done
OM_STRUCT_ODOO_SOURCES=$sources cargo test --release --test oracle odoo_ -- --ignored
