# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
from . import models


def _post_init_hook(env):
    if env.user.active:
        env.ref("sale.rule_archive").active = True
