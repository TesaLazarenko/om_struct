#!/bin/sh
# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
# Installs Odoo of one version into a database in Docker and compares groups, access rights and
# visible records with the answers of the library.
# usage: tests/oracle/access.sh DIR_WITH_ODOO_VERSIONS VERSION [NAME DIR_WITH_ADDONS MODULES]
set -eu
sources=$(cd "$1" && pwd)/$2
version=$2
name=${3:-$version}
addons=${4:-}
modules=${5:-account,crm,event,fleet,hr_attendance,hr_expense,hr_holidays,hr_recruitment,hr_timesheet,l10n_in,lunch,maintenance,mass_mailing,mrp,point_of_sale,product_expiry,project,purchase,repair,sale_management,stock,survey,website,website_sale}
cd "$(dirname "$0")/../.."
work=$PWD/target/oracle/access/$name
mkdir -p "$work"
# Only for this set of applications it is known how much there is to compare.
if [ $# -lt 5 ]; then : >"$work/usual"; else rm -f "$work/usual"; fi
# The library is built first: an installation takes much longer than an error in the code.
cargo test --offline -q --profile quick --test access --no-run
box=om-struct-access-$name
clean() {
    docker rm -f "$box-odoo" "$box-db" >/dev/null 2>&1 || true
    docker network rm "$box" >/dev/null 2>&1 || true
}
clean
trap clean EXIT
docker network create "$box" >/dev/null
docker run -d --rm --name "$box-db" --network "$box" --memory 1500m \
    -e POSTGRES_USER=odoo -e POSTGRES_PASSWORD=odoo -e POSTGRES_DB=postgres \
    postgres:17 -c fsync=off -c synchronous_commit=off -c full_page_writes=off >/dev/null
until docker exec "$box-db" pg_isready -q -U odoo; do sleep 1; done
sleep 2
paths=/src/addons,/src/odoo/addons
if [ -n "$addons" ]; then
    addons=$(cd "$addons" && pwd)
    paths=$paths,/extra
fi
# The image has its own copy of Odoo, which the sources must not be mixed with.
odoo() {
    docker run --rm -i --name "$box-odoo" --network "$box" --memory 4g \
        --tmpfs /usr/lib/python3/dist-packages/odoo --entrypoint python3 \
        -v "$sources:/src:ro" -v "$work:/answers:ro" -v "${addons:-$sources/addons}:/extra:ro" \
        "odoo:$version" /src/odoo-bin "$@" --db_host "$box-db" --db_user odoo --db_password odoo \
        -d test --addons-path "$paths" --no-http --log-level=warn
}
# The installed database is kept, so that a next run only compares.
if [ -f "$work/complete.dump" ]; then
    docker exec "$box-db" createdb -U odoo test
    docker exec -i "$box-db" pg_restore -U odoo -d test --no-owner -j 1 <"$work/complete.dump"
else
    odoo -i "$modules" --without-demo=all --stop-after-init >"$work/install.log" 2>&1
    docker exec "$box-db" psql -qAt -U odoo test \
        -c "SELECT name FROM ir_module_module WHERE state = 'installed' ORDER BY name" >"$work/modules.txt"
    docker exec "$box-db" pg_dump -Fc -Z1 -U odoo test >"$work/installed.dump"
    mv "$work/installed.dump" "$work/complete.dump"
fi
OM_STRUCT_ACCESS=$work OM_STRUCT_ODOO=$sources OM_STRUCT_ADDONS=$addons \
    cargo test --offline --profile quick --test access -- --ignored --nocapture >"$work/answers.log" 2>&1
odoo shell <tests/oracle/access.py >"$work/shell.log" 2>&1 || true
grep '^RESULT' "$work/shell.log" | cut -d' ' -f2- >"$work/result.txt" || true
cat "$work/result.txt"
grep -q '^complete$' "$work/result.txt" || {
    tail -30 "$work/shell.log" >&2
    exit 1
}
! grep -q '^different' "$work/result.txt"
