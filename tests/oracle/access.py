# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
"""Compares the answers of the library about access with a database of Odoo.

Runs in ``odoo-bin shell``; the answers in ``/answers`` are written by ``tests/access.rs``.
"""

import ast
import collections
import pathlib
import sys

from odoo import SUPERUSER_ID, api, modules, release
from odoo.exceptions import AccessError
from odoo.modules import loading
from odoo.tools.safe_eval import safe_eval

env = globals()["env"]
VERSION = release.version_info[0]
OPERATIONS = ("read", "write", "create", "unlink")
RECORDS_AT_MOST = 300
GROUPS = "group_ids" if VERSION >= 19 else "groups_id"

# A comparison of fewer things than this means that a part was skipped. The numbers are a little
# below those of the usual set of applications.
AT_LEAST = {
    "access records": 1500,
    "creation": 15,
    "fields": 140_000,
    "groups": 100,
    "models with records": 290,
    "operations": 300_000,
    "parts of records": 1700,
    "records": 135_000,
    "users": 100,
}

# Any database has some of these.
ALWAYS = ("access records", "fields", "groups", "operations", "records", "users")

OTHER_REFUSAL = "refused for something else than a parent"

compared = collections.Counter()
skipped = collections.Counter()
differences = collections.defaultdict(list)
uncertain = collections.Counter()


def lines(name):
    with open(f"/answers/{name}", encoding="utf-8") as file:
        return [line.split("\t") for line in file.read().split("\n") if line]


def names(text):
    return set(filter(None, text.split(",")))


def compare(what, key, ours, odoo, certain=True, model=None):
    compared[what] += 1
    if ours == odoo:
        return
    if certain:
        differences[what].append(f"{key}: ours {ours!r}, odoo {odoo!r}")
    else:
        uncertain[what, model or key] += 1


def xmlids(records):
    return {record.id: xmlid for record, xmlid in zip(records, map(records.get_external_id().get, records.ids))}


def group_closure(group):
    if VERSION >= 19:
        return group.all_implied_ids - group
    return group.trans_implied_ids - group


def compare_groups(answers, switched, known):
    """Groups that a setting or code gives to others may be on in the database."""
    groups = env["res.groups"].with_context(active_test=False).search([])
    ids = xmlids(groups)
    odoo = {ids[group.id]: {ids[one.id] for one in group_closure(group)} for group in groups}
    odoo.pop("", None)
    for xmlid in sorted(odoo.keys() | answers.keys()):
        ours, theirs = answers.get(xmlid), odoo.get(xmlid)
        if ours is not None and theirs is not None:
            for extra in sorted((theirs - ours) & switched):
                uncertain["groups", f"with {extra}, which code or a setting switches"] += 1
            theirs -= switched - ours
        compare("groups", xmlid, ours, theirs, xmlid in known or ours is None)


def align_groups(direct):
    """Undoes what hooks changed, so that later answers are about the same groups."""
    for xmlid, implied in direct.items():
        group = env.ref(xmlid, raise_if_not_found=False)
        wanted = [env.ref(one).id for one in implied if env.ref(one, raise_if_not_found=False)]
        if group and set(group.implied_ids.ids) != set(wanted):
            group.implied_ids = [(6, 0, wanted)]
    env.flush_all()


def access_models():
    return ("ir.access",) if VERSION >= 20 else ("ir.model.access", "ir.rule")


def record_facts(record):
    if record._name == "ir.access":
        groups, domain = record.group_id, record.domain
        allowed = [name for name, letter in zip(OPERATIONS, "rucd") if letter in (record.operation or "")]
    else:
        is_rule = record._name == "ir.rule"
        groups = record.groups if is_rule else record.group_id
        domain = record.domain_force if is_rule else ""
        allowed = [name for name in OPERATIONS if record[f"perm_{name}"]]
    ids = xmlids(groups)
    return (
        "grant" if record._name == "ir.model.access" or (VERSION >= 20 and groups) else "rule",
        record.model_id.model if not isinstance(record.model_id, str) else record.model_id,
        set(ids.values()),
        set(allowed),
        bool(record.active),
        " ".join((domain or "").split()),
    )


def compare_records():
    odoo = {}
    for model in access_models():
        records = env[model].with_context(active_test=False).search([])
        ids = xmlids(records)
        odoo.update({ids[record.id]: record_facts(record) for record in records if ids[record.id]})
    ours = {}
    certain = {}
    for xmlid, role, model, groups, operations, active, domain, known in lines("records.tsv"):
        text = " ".join(ast.literal_eval(domain).split())
        ours[xmlid] = (role, model, names(groups), names(operations), active == "true", text)
        certain[xmlid] = known == "true"
    for xmlid in sorted(odoo.keys() | ours.keys()):
        compare("access records", xmlid, ours.get(xmlid), odoo.get(xmlid), certain.get(xmlid, True))


def make_users(groups):
    users = {}
    context = {"no_reset_password": True, "mail_create_nosubscribe": True, "mail_notrack": True}
    for number, xmlid in enumerate(sorted(groups)):
        group = env.ref(xmlid, raise_if_not_found=False)
        if not group:
            continue
        values = {"name": f"om {number}", "login": f"om_{number}", GROUPS: [(6, 0, group.ids)]}
        try:
            with env.cr.savepoint():
                user = env["res.users"].with_context(**context).create(values)
                env.flush_all()
                # `hr_holidays` takes its group away from users who approve nothing.
                env.cr.execute(
                    "INSERT INTO res_groups_users_rel (gid, uid) VALUES (%s, %s) ON CONFLICT DO NOTHING",
                    (group.id, user.id),
                )
                users[xmlid] = user
        except Exception as error:
            skipped[f"user of {xmlid}: {type(error).__name__}"] += 1
    env.flush_all()
    env.invalidate_all()
    if VERSION >= 20:
        for name in ("default", "groups", "stable"):
            env.transaction.invalidate_ormcache(name)
        env.transaction.clear_access_cache()
    else:
        env.registry.clear_all_caches()
    return users


def has_access(model, operation):
    if VERSION == 17:
        return bool(model.check_access_rights(operation, raise_exception=False))
    return bool(model.has_access(operation))


def compare_operations(answers, users):
    seen = {model for _group, model, _operation in answers}
    for model in sorted(set(env.registry.models) ^ seen):
        compare("models", model, model in seen, model in env.registry.models)
    for (group, name, operation), (certain, answer) in answers.items():
        if group not in users or name not in env.registry.models:
            continue
        if answer[0] == "unknown":
            skipped["operations that the library does not know"] += 1
            continue
        ours = answer[0] != "denied"
        odoo = has_access(env[name].with_user(users[group]), operation)
        compare("operations", f"{group} {operation} {name}", ours, odoo, certain, name)


def sees_field(model, name):
    if VERSION >= 19:
        return bool(model._has_field_access(model._fields[name], "read"))
    try:
        model.check_field_access_rights("read", [name])
    except AccessError:
        return False
    return True


def compare_fields(users):
    answers = {(model, field): (certain == "true", names(groups)) for model, field, certain, groups in lines("fields.tsv")}
    for name in sorted(env.registry.models):
        for field in env[name]._fields.values():
            certain, groups = answers.get((name, field.name), (True, None))
            if groups is None and not field.groups:
                continue
            for group, user in users.items():
                ours = groups is None or group in groups
                odoo = sees_field(env[name].with_user(user), field.name)
                compare("fields", f"{group} {name}.{field.name}", ours, odoo, certain, f"{name}.{field.name}")


class Expected:
    """The records that a filter of the library lets through."""

    def __init__(self, user):
        self.env = env(user=user.id)
        rules = self.env["ir.access" if VERSION >= 20 else "ir.rule"]
        self.context = rules._eval_context()
        self.known = {}

    def ids(self, model, answer, ids):
        key = (model, repr(answer), tuple(ids))
        if key not in self.known:
            self.known[key] = self.find(model, answer, ids)
        return self.known[key]

    def find(self, model, answer, ids):
        kind = answer[0]
        if kind in ("denied", "nothing"):
            return set()
        if VERSION == 17 and kind == "all" and getattr(env[model], "_table_query", None):
            # Odoo 17 asks the database, and the query of a report may take only the companies of the user.
            answer = ("domain", "[]")
        elif kind == "all":
            return set(ids)
        if kind == "and":
            return set.intersection(*(self.ids(model, part, ids) for part in answer[1]))
        if kind == "or":
            return set.union(*(self.ids(model, part, ids) for part in answer[1]))
        if kind == "parent":
            _kind, field, parent, inner = answer
            links = {record.id: record[field].id for record in env[model].browse(ids)}
            allowed = self.ids(parent, inner, sorted(set(filter(None, links.values()))))
            return {record for record, link in links.items() if link in allowed}
        domain = safe_eval(answer[1].strip(), self.context) if answer[1].strip() else []
        domain = [("id", "in", ids), *domain] if isinstance(domain, list) else domain
        records = self.env[model].sudo().with_context(active_test=False)
        return set(records.search(domain).ids)


def allowed_records(records, operation):
    if VERSION == 17:
        if not records.check_access_rights(operation, raise_exception=False):
            return set()
        return set(records._filter_access_rules(operation).ids)
    return set(records._filtered_access(operation).ids)


def compare_visible_records(answers, users):
    samples = {}
    for name in sorted({model for _group, model, _operation in answers}):
        model = env.get(name)
        if model is None or model._abstract or not model._auto and not getattr(model, "_table_query", True):
            continue
        try:
            with env.cr.savepoint():
                found = model.sudo().with_context(active_test=False).search([], limit=RECORDS_AT_MOST)
        except Exception as error:
            skipped[f"no search in {name}: {type(error).__name__}"] += 1
            continue
        if found:
            samples[name] = sorted(found.ids)
    compared["models with records"] = len(samples)
    expected = {group: Expected(user) for group, user in users.items()}
    for (group, name, operation), (certain, answer) in answers.items():
        if group not in users or name not in samples or answer[0] in ("unknown", "creation"):
            continue
        ids = samples[name]
        try:
            with env.cr.savepoint():
                records = env[name].with_user(users[group]).browse(ids)
                odoo = allowed_records(records, operation)
                ours = expected[group].ids(name, answer, ids)
        except Exception as error:
            skipped[f"records of {name}: {type(error).__name__}"] += 1
            continue
        compared["parts of records"] += 0 < len(odoo) < len(ids)
        compare("records", f"{group} {operation} {name}", len(ours), len(odoo), certain, name) if ours != odoo else compare(
            "records", "", 0, 0
        )


def refused_parent(model, values, parents):
    """The parent that a user is not allowed to create, or ``None``."""
    try:
        with env.cr.savepoint():
            model.create([values])
            env.flush_all()
    except AccessError as error:
        return next((parent for parent in parents if f"({parent})" in str(error)), OTHER_REFUSAL)
    return None


def compare_creation(answers, users):
    """Creates a copy of a record with a new parent as a user of each group."""
    for name in sorted(env.registry.models):
        model = env[name]
        if model._abstract or not model._inherits:
            continue
        # Rules of companies would refuse a copy of a record of another company.
        has_company = "company_id" in model._fields and model._fields["company_id"].store
        own = [("company_id", "in", [False, env.company.id])] if has_company else []
        sample = model.sudo().with_context(active_test=False).search(own, limit=1)
        if not sample:
            continue
        try:
            with env.cr.savepoint():
                values = sample.copy_data()[0]
        except Exception as error:
            skipped[f"no copy of {name}: {type(error).__name__}"] += 1
            continue
        for field in model._inherits.values():
            values.pop(field, None)
        for group, user in users.items():
            certain, answer = answers.get((group, name, "create"), (True, ("denied",)))
            if answer[0] in ("denied", "unknown"):
                continue
            ours = answer[1] if answer[0] == "creation" else None
            try:
                odoo = refused_parent(model.with_user(user), values, model._inherits)
            except Exception as error:
                skipped[f"creation of {name}: {type(error).__name__}"] += 1
                continue
            # Whether the user may create the parent is a part of the comparison of operations.
            if odoo == OTHER_REFUSAL:
                skipped[f"creation of {name}: {odoo}"] += 1
                continue
            compare("creation", f"{group} {name}", ours, odoo, certain, name)


def clear_after_failures():
    """What a module did not finish computing for its demo data must not be computed later."""
    load = loading.load_demo

    def load_demo_of_module(env, *arguments):
        is_loaded = load(env, *arguments)
        if not is_loaded:
            env.clear()
        return is_loaded

    loading.load_demo = load_demo_of_module


def load_demo():
    """Demo data gives records to compare; the access records that it adds are removed."""
    global env
    clear_after_failures()
    known = {model: set(env[model].with_context(active_test=False).search([]).ids) for model in access_models()}
    if VERSION >= 19:
        # Demo data may install a module, which takes a cursor of its own.
        env.cr.rollback()
        del env.cr.commit
        loading.force_demo(env)
        env.cr.commit()
        registry = modules.registry.Registry(env.cr.dbname)
        env = api.Environment(registry.cursor(), SUPERUSER_ID, {})
        env.cr.commit = lambda: None
    else:
        loading.force_demo(env)
    for model, ids in known.items():
        added = env[model].with_context(active_test=False).search([("id", "not in", sorted(ids))])
        added.unlink()


def main():
    env.cr.commit = lambda: None
    groups = {line[0]: names(line[1]) for line in lines("groups.tsv")}
    direct = {line[0]: names(line[2]) for line in lines("groups.tsv")}
    switched = {line[0] for line in lines("groups.tsv") if line[3] == "true"}
    known = {line[0] for line in lines("groups.tsv") if line[4] == "true"}
    compare_groups(groups, switched, known)
    compare_records()
    align_groups(direct)
    answers = {
        (group, model, operation): (certain == "true", ast.literal_eval(answer))
        for group, model, operation, certain, answer in lines("decisions.tsv")
    }
    users = make_users(groups)
    compared["users"] = len(users)
    compare_operations(answers, users)
    compare_fields(users)
    load_demo()
    align_groups(direct)
    if VERSION >= 19:
        users = make_users(groups)
    compare_visible_records(answers, users)
    compare_creation(answers, users)


def report():
    for what, count in sorted(compared.items()):
        print(f"RESULT compared {what}: {count}")
    for what, count in sorted(skipped.items()):
        print(f"RESULT skipped {what}: {count}")
    for (what, key), count in sorted(uncertain.items()):
        print(f"RESULT uncertain {what} {key}: {count}")
    for what, found in sorted(differences.items()):
        print(f"RESULT different {what}: {len(found)}")
        for line in found[:40]:
            print(f"RESULT   {line}")


def check_amounts():
    is_usual = pathlib.Path("/answers/usual").exists()
    at_least = AT_LEAST if is_usual else dict.fromkeys(ALWAYS, 1)
    for what, least in at_least.items():
        if compared[what] < least:
            differences["amount"].append(f"only {compared[what]} {what} compared, expected {least} or more")


try:
    main()
    check_amounts()
finally:
    report()
    sys.stdout.flush()
    env.cr.rollback()
print("RESULT complete")
