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
# The mark is made after all packages: an installation that stopped is continued.
if [ ! -f "$environment/complete" ]; then
    [ -d "$environment" ] || uv venv -q --python 3.12 "$environment"
    mkdir -p target/oracle
    grep -viE '^(psycopg2|python-ldap)' "$sources/20.0/requirements.txt" >target/oracle/requirements-oca.txt
    uv pip install -q --python "$environment/bin/python" -r target/oracle/requirements-oca.txt \
        psycopg2-binary==2.9.13 google-auth==2.63.7 phonenumbers==9.0.46 \
        bokeh==3.10.2 mpld3==0.5.12 pandas==3.0.6 fastapi==0.168.5 email-validator==2.4.0 \
        python-multipart==0.0.37 a2wsgi==1.10.11 parse-accept-language==0.1.2 ujson==6.1.0
    touch "$environment/complete"
fi
set --
for repository in "$oca"/*/; do
    set -- "$@" --addons "$repository"
done
# No network: a module may try to download something while it is imported.
PYTHONHASHSEED=0 unshare -rn "$environment/bin/python" tests/oracle/dump.py "$sources/19.0" target/oracle/oca-19.0 \
    --stub-missing --preload pandas --preload bokeh.plotting --jobs 6 "$@" 2>target/oracle/oca-errors.log || {
    tail -20 target/oracle/oca-errors.log >&2
    exit 1
}
"$environment/bin/python" tests/oracle/records.py target/oracle/oca-19.0/records.tsv \
    "$sources/19.0/odoo/addons" "$sources/19.0/addons" "$oca"/*/
OM_STRUCT_ODOO_SOURCES=$sources OM_STRUCT_OCA=$oca cargo test --profile quick --test oracle oca_ -- --ignored --nocapture
