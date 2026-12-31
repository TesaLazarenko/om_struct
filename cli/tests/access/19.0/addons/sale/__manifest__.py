# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
{
    "name": "Sale",
    "depends": ["base"],
    "data": [
        "security/groups.xml",
        "security/ir.model.access.csv",
        "security/rules.xml",
    ],
    "post_init_hook": "_post_init_hook",
}
