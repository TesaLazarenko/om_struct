# om_struct для Python

**Українська** | [English](README.en.md)

Пакет відповідає, які поля й методи має модель Odoo з погляду вибраного модуля, з якими аргументами, хто їх додав або
перевизначив, хто має доступ до моделі та її записів і де це написано. Odoo не запускається, база даних не потрібна. Що
це за бібліотека й що вона підтримує, описано в [головному README](../README.md).

Якщо потрібна відповідь у терміналі, а не у своєму коді, візьміть [програму `om-struct`](../cli/README.md): вона
відповідає на ті самі питання однією командою.

- [Установлення](#установлення)
- [Перший приклад](#перший-приклад)
- [Об'єкти пакета](#обєкти-пакета)
- [Готові приклади](#готові-приклади)
- [Перш ніж показати помилку](#перш-ніж-показати-помилку)
- [Винятки](#винятки)
- [Для інструментів, які запускаються часто](#для-інструментів-які-запускаються-часто)

## Установлення

Потрібен Python 3.10 або новіший. На Linux команда сама бере готовий пакет для вашого процесора; запускайте її у
віртуальному середовищі (`python3 -m venv venv && . venv/bin/activate`):

```bash
pip install "https://github.com/TesaLazarenko/om_struct/releases/download/v0.5.2/om_struct-0.5.2-cp310-abi3-manylinux_2_17_$(uname -m).whl"
```

Файли всіх версій лежать на сторінці [випусків](https://github.com/TesaLazarenko/om_struct/releases). Один файл
підходить для всіх версій Python, тож вибирайте його за системою:

| Система | Що є в назві файла |
|---|---|
| Linux, Intel або AMD | `manylinux_2_17_x86_64` |
| Linux, ARM | `manylinux_2_17_aarch64` |

Для Alpine Linux і macOS пакет треба зібрати, і для цього потрібен [Rust](https://rustup.rs). З клону репозиторію:

```bash
pip install ./python
```

Або прямо з GitHub:

```bash
pip install "git+https://github.com/TesaLazarenko/om_struct.git#subdirectory=python"
```

## Перший приклад

Перший аргумент `Project` — каталог, у якому лежить пакет `odoo`. Другий — список каталогів, **у яких лежать** ваші
модулі, а не самі модулі.

```python
from om_struct import Project, Status

project = Project("/src/odoo", ["/src/my_addons"])
view = project.snapshot().view("sale_extra")  # модуль з усіма залежностями

order = view.model("sale.order")  # Model або None
if order is not None:
    field = order.field("partner_id")  # Field або None
    if field is not None:
        print(field.kind, field.comodel, field.definitions[0].location)
    method = order.method("action_confirm")
    if method is not None:
        print(method.signature)
        for step in method.definitions:  # у порядку super()
            print(step.owner.qualified_name, step.location)

    answer = order.lookup("total_weight")
    if answer.status is Status.ABSENT:
        print("такої назви немає")
    elif answer.status is Status.UNKNOWN:
        print("не можна сказати:", *answer.gaps)
```

`None` означає лише «не знайдено». Чи можна цьому вірити, каже `lookup`:

- `ABSENT`: такої назви немає, звертатися до неї помилка;
- `UNKNOWN`: щось, що могло б визначити цю назву, не вдалося зрозуміти; `gaps` пояснюють, що саме.

Коли буває `UNKNOWN`, описано в [головному README](../README.md#три-відповіді-замість-двох).

## Об'єкти пакета

```text
Project → Snapshot → View → Model → Field, Method, Attribute
                       │      │       └ definitions → MemberDefinition → owner (Definition), extent, content
                       │      └ decision → Decision → grants, group_rules, restrictions (AccessRecord)
                       └ groups → Group → access (AccessRecord), implied, fields
```

| Об'єкт | Що це | Головне в ньому |
|---|---|---|
| `Project` | де лежать сорці | `snapshot()`, `refresh()`, `fingerprint(модуль)`, `version` |
| `Snapshot` | знімок: усі модулі в одну мить | `view(модуль)`, `view_all()`, `modules`, `module_of(шлях)`, `definition_of(назва)`, `problems`, `has_changed_files()` |
| `View` | погляд: що бачить один модуль | `model(назва)`, `lookup(назва)`, `models`, `modules`, `gaps`, `fingerprint()`, `group(назва)`, `groups`, `access_records` |
| `Module` | модуль | `name`, `path`, `depends`, `auto_install`, `definitions`, `unavailability`, `records`, `group_uses()` |
| `Model` | модель, якою її бачить погляд | `field(назва)`, `method(назва)`, `member(назва)`, `lookup(назва)`, `lookup_field(назва)`, `lookup_method(назва)`, `fields`, `methods`, `linearization`, `declared_by`, `kind`, `inherits`, `gaps`, `access`, `decision(операція, групи)` |
| `Field` | поле після злиття всіх визначень | `kind`, `comodel`, `argument(назва)`, `arguments`, `definitions`, `delegation`, `related_field`, `visibility`, `is_visible_to(групи)`, `groups_in_views()` |
| `Method` | метод з усіма перевизначеннями | `signature`, `binding`, `definitions` |
| `Attribute` | атрибут, який не є ні полем, ні методом | `name`, `definitions` |
| `Definition` | один `class` у файлі | `qualified_name`, `module`, `model`, `inherit`, `members`, `location`, `extent` |
| `MemberDefinition` | одне визначення поля чи методу | `owner`, `location`, `extent`, `content`, `is_implicit`, `is_computed` |
| `Group` | група користувачів | `xmlid`, `full_name`, `implied`, `all_implied`, `all_implied_by`, `access`, `fields`, `uses()`, `switches()` |
| `AccessRecord` | дозвіл, правило або обмеження | `role`, `model`, `groups`, `operations`, `domain`, `filter`, `is_active`, `definitions` |
| `Decision` | що дозволено користувачеві з цими групами | `allowed`, `filter`, `grants`, `group_rules`, `restrictions`, `granted_to()`, `needs()`, `denial`, `gaps` |
| `RecordDefinition` | один запис у файлі даних | `model`, `xmlid`, `fields`, `extent` |
| `Signature` | параметри методу | `parameters` (`name`, `kind`, `default`, `annotation`), `returns` |

`location` — місце назви, а `extent` — усе визначення з декораторами: `path`, `start_line`, `end_line` і `text()`. Пакет
має типи, і кожен член описано англійською в докстрингу, тож решту підкаже редактор.

## Готові приклади

### Надрукувати код поля чи методу

```python
from om_struct import Model


def code(model: Model, name: str) -> str:
    """Усі визначення члена, першим те, що діє."""
    member = model.member(name)
    extents = [step.extent for step in member.definitions] if member is not None else []
    # `None` мають члени, які додає сама Odoo, наприклад `create_uid`.
    return "\n\n".join(f"# {extent}\n{extent.text()}" for extent in extents if extent)
```

Текст зберігає свої відступи, тому його можна знову знайти у файлі. `textwrap.dedent` здебільшого їх прибирає, але не
тоді, коли в коді є рядковий літерал без відступів. `text()` читає файл у мить виклику.

### Знайти забутий `depends`

Погляд бачить лише `depends`. `view_all()` бачить усе, тому знає, якого модуля там бракує:

```python
from om_struct import View


def missing_depends(view: View, name: str) -> list[str]:
    """Модулі, які оголошують модель, якої погляд не має або лише розширює."""
    model = view.model(name)
    if model is not None and model.declared_by:
        return []
    everywhere = view.snapshot.view_all().model(name)
    return [module.name for module in everywhere.declared_by] if everywhere is not None else []
```

Модель, яку видимі модулі лише розширюють, теж знаходиться, але її `declared_by` порожній.

### Перевірити шлях на зразок `partner_id.country_id.code`

```python
from om_struct import Model, ModelKind, Status, View

RELATIONAL = {"many2one", "one2many", "many2many", "many2one_reference", "reference"}


def check_path(view: View, model_name: str, path: str) -> str | None:
    """Що не так зі шляхом полів; `None`, якщо все гаразд або сказати не можна."""
    names = path.split(".") if path else []
    for position, name in enumerate(names, 1):
        model = view.model(model_name)
        if model is None:
            return None
        field = model.field(name)
        if field is None:
            return what_is_missing(model, name)
        if position == len(names):
            return None
        if field.kind not in RELATIONAL:
            return f"{name} of {model_name} does not lead to a model"
        if not isinstance(field.comodel, str):
            return None
        model_name = field.comodel
    return None


def what_is_missing(model: Model, name: str) -> str | None:
    if model.lookup_field(name).status is not Status.ABSENT:
        return None
    if model.lookup(name).status is Status.FOUND:
        return f"{name} of {model.name} is not a field"
    # Домішка може розраховувати на поля моделей, які її успадкують.
    is_mixin = model.kind is ModelKind.ABSTRACT
    return None if is_mixin else f"{model.name} has no field {name}"
```

Повний пробний плагін mypy лежить у [tests/mypy_plugin.py](tests/mypy_plugin.py).

### Дізнатися, що дозволено групі

Для `explain(order, "write", ["sales_team.group_sale_salesman"])` це буде дозвіл, правила й обмеження з їхніми доменами
та рядками у файлах, а для `"unlink"` назва групи, яка може видаляти:

```python
from om_struct import Model


def explain(model: Model, operation: str, groups: list[str]) -> str:
    """Записи, які відкривають операцію, або групи, які її мають."""
    decision = model.decision(operation, groups)
    if decision.allowed is False:
        openers = ", ".join(group.xmlid for group in decision.granted_to()) or "nobody"
        return f"{operation} on {model.name} is granted to {openers}"
    records = [*decision.grants, *decision.group_rules, *decision.restrictions]
    return "\n".join(
        f"{record.role.value} {record.xmlid} {record.domain} {record.definitions[0].location}"
        for record in records
    )
```

Операція це `"read"`, `"write"`, `"create"` або `"unlink"`. Групи називають зовнішніми id; включені в них додаються
самі. Чи бачить група поле, каже `field.is_visible_to([…])`.

- **`allowed` каже про модель, `filter` про записи.** `filter.kind` дорівнює `"all"`, коли видно все, і `"nothing"`,
  коли жоден запис не проходить. Інакше це домени, з'єднані через `"and"`, `"or"` і `"parent"` (перехід до батька з
  `_inherits`). Домен лежить у `filter.record.domain` як текст.
- **`base.group_user` сама не додається.** Кожен користувач Odoo має її, `base.group_portal` або `base.group_public`.
  Якщо ваша група її не включає, назвіть обидві.
- **`gaps` називають місця, де втручається код:** перевизначений `_check_access`, обчислений домен, хук установлення.

## Перш ніж показати помилку

**Спершу подивіться `snapshot.problems`.** Биті файли, маніфести, які не читаються, і каталоги без модулів потрапляють
туди, а винятку не дають. Якщо в списку addons вказано сам модуль, а не каталог, у якому він лежить, це теж буде там.
Якщо ж каталогу немає зовсім, `Project` одразу дає `UnreadableDirectoryError`.

**Не вірте `ABSENT` у домішках (mixin).** Абстрактна модель може звертатися до полів, які є лише в моделей, що її
успадкують. Бібліотека відповідає про ту модель, про яку спитали, тому моделі з `ModelKind.ABSTRACT` пропускайте або
питайте про нащадків. Те саме з файлами в `tests/`: Odoo не вантажить оголошених там моделей, і бібліотека теж.

**Значення може бути `Computed`.** `field.argument("selection")` — список, коли його видно з сорців, зокрема через
константу з іншого файла, якщо той задає її один раз. Те, що потребує виконання коду, — це `Computed` з текстом виразу,
і він може стояти й усередині списку: `[("draft", Computed)]`.

**Крок методу може не мати `content`.** У `method.definitions` є все, що стоїть під цією назвою. Присвоєння на зразок
`_compute_name = other_function` не є ні полем, ні методом, тому його `content` — `None`.

**Сигнатура показана такою, як записана.** Декоратор може змінити те, що насправді передають.

## Винятки

Усі винятки успадковують `OmStructError`.

| Виняток | Коли |
|---|---|
| `NotOdooError` | за першим шляхом немає пакета `odoo` |
| `UnsupportedVersionError` | версія не 17.0, 18.0, 19.0 чи 20.0. Для проміжної, як-от `saas~18.3`, назвіть правила самі: `Project(odoo, addons, version="18.0")` |
| `UnreadableDirectoryError` | каталог модулів не вдається прочитати |
| `UnknownModuleError` | `view` отримав назву, якої немає в жодному каталозі |
| `UnreadableManifestError` | маніфест модуля, який отримав `view`, не читається |
| `ChangedFileError` | файл змінили після знімка: візьміть новий знімок |
| `UnreadableFileError` | файл більше не читається |
| `UnknownGroupError` | `decision` чи `is_visible_to` отримали групу, якої погляд не має |
| `ExclusiveGroupsError` | названі групи виключають одна одну, наприклад `base.group_user` і `base.group_portal` |

## Для інструментів, які запускаються часто

- `project.fingerprint(модуль)`, відбиток модуля, дивиться лише на назви, розміри й час зміни файлів. Якщо від минулого
  запуску він той самий, нічого читати не треба.
- Якщо змінився, порівняйте `view.fingerprint()`: він інший лише тоді, коли змінилася структура, а не коментар чи тіло
  методу.
- Для прав є своя пара: `project.data_fingerprint(модуль)` дивиться на файли даних, `view.access_fingerprint()` на
  групи, записи доступу й групи полів. Тримайте їх разом із двома першими: самі поля й методи приходять з Python.
- Права читаються, коли про них уперше спитали, і відповідають файлам на цю мить. Їхні помилки дає
  `snapshot.data_problems()`.
- Відбитки змінюються з версією пакета, бо інакшими можуть стати й відповіді.
- У довгому процесі викликайте `project.refresh()` і беріть новий знімок; незмінені файли вдруге не розбираються, а
  після правки вмісту виконуються заново лише файли, яких вона торкається.
- Жоден відбиток файлів не помічає файла, який змінили без зміни розміру й часу, а `project.fingerprint` не дивиться на
  модулі, які імпортовано, але не вказано в `depends`.
- Якщо процес робить `fork`, то це має статися до запуску потоків, які користуються проєктом.
