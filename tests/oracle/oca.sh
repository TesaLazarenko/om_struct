#!/bin/sh
# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
# Compares the library with the real Odoo on all repositories of OCA for 19.0.
# usage: tests/oracle/oca.sh DIR_WITH_ODOO_VERSIONS DIR_WITH_OCA_REPOSITORIES
set -eu
sources=$(cd "$1" && pwd)
oca=$(cd "$2" && pwd)
cd "$(dirname "$0")/../.."
environment=target/oracle/venv-oca
if [ ! -d "$environment" ]; then
    uv venv -q --python 3.12 "$environment"
    grep -viE '^(psycopg2|python-ldap)' "$sources/20.0/requirements.txt" >target/oracle/requirements-oca.txt
    uv pip install -q --python "$environment/bin/python" -r target/oracle/requirements-oca.txt \
        psycopg2-binary google-auth phonenumbers bokeh mpld3 pandas \
        fastapi email-validator python-multipart a2wsgi parse-accept-language ujson
fi
set --
for repository in "$oca"/*/; do
    set -- "$@" --addons "$repository"
done
# No network: a module may try to download something while it is imported.
PYTHONHASHSEED=0 unshare -rn "$environment/bin/python" tests/oracle/dump.py "$sources/19.0" target/oracle/oca-19.0 \
    --stub-missing --preload pandas --preload bokeh.plotting --jobs 6 "$@" 2>target/oracle/oca-errors.log
OM_STRUCT_ODOO_SOURCES=$sources OM_STRUCT_OCA=$oca cargo test --release --test oracle oca -- --ignored --nocapture
