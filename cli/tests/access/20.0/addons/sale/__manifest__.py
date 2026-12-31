# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
{
    "name": "Sale",
    "depends": ["base"],
    "data": ["security/groups.xml", "security/ir.access.csv"],
    "post_init_hook": "_post_init_hook",
}
