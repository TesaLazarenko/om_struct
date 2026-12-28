#!/bin/sh
# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
# Creates the Python environments in which the real Odoo can be imported.
# usage: tests/oracle/setup.sh DIR_WITH_ODOO_VERSIONS   (17.0, 18.0, 19.0 and 20.0 inside)
set -eu
sources=$1
target=$(dirname "$0")/../../target/oracle
mkdir -p "$target"
create() {
    environment=$target/venv-$1
    [ -d "$environment" ] || uv venv -q --python 3.12 "$environment"
    grep -viE '^(psycopg2|python-ldap)' "$sources/$1/requirements.txt" >"$target/requirements-$1.txt"
    uv pip install -q --python "$environment/bin/python" -r "$target/requirements-$1.txt" \
        psycopg2-binary==2.9.13 google-auth==2.63.7 phonenumbers==9.0.46
}
create 18.0
create 20.0
