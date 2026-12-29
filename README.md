# om_struct

**Українська** | [English](README.en.md)

Показує, з чого насправді складається модель Odoo: які в неї поля й методи, хто їх додав чи перевизначив, у якому
порядку працює `super()` і в якому файлі це написано. Читає самі сорці, тож Odoo не запускається й база даних не
потрібна.

**Навіщо це.** Модель в Odoo розкидана по багатьох модулях: `sale.order` доповнюють десятки з них. Пошук по тексту
знайде всі збіги, але не скаже, які з них бачить ваш модуль, що викличеться першим і чи існує поле в цій версії Odoo.
`om_struct` відповідає на це за правилами самої Odoo (`_inherit`, `_inherits`, `depends`, порядок завантаження модулів).

Підтримуються Odoo 17.0, 18.0, 19.0 і 20.0.

## Що вибрати

Проєкт складається з трьох частин. Відповіді в них однакові, різниться лише те, як ви питаєте:

| Частина | Для кого | Як отримати | Посібник |
|---|---|---|---|
| **Програма `om-struct`** | розробник у терміналі, AI-агент, перевірка в CI | один готовий файл для Linux | [cli/README.md](cli/README.md) |
| **Пакет Python `om_struct`** | власний скрипт, лінтер чи плагін на Python | готовий пакет для Linux, Python 3.10+ | [python/README.md](python/README.md) |
| **Крейт Rust `om_struct`** | інструмент на Rust | залежність на цей репозиторій | [розділ нижче](#крейт-rust) |

Якщо не певні, почніть з програми: її не треба програмувати.

## Програма `om-struct`

Одна команда в терміналі замість пошуку по сорцях. Python, Rust і Odoo для неї встановлювати не треба, досить сорців
Odoo.

```bash
curl -fL --create-dirs -o ~/.local/bin/om-struct "https://github.com/TesaLazarenko/om_struct/releases/latest/download/om-struct-linux-$(uname -m)" && chmod +x ~/.local/bin/om-struct
```

**Хто визначає метод і що викличеться першим**, якщо дивитися з модуля `sale_stock`:

```bash
om-struct method sale.order _action_confirm -m sale_stock
```

```text
sale.order._action_confirm(self), seen from sale_stock
defined in, the first is called first:
  sale_stock  /src/odoo/addons/sale_stock/models/sale_order.py:219-221
  sale  /src/odoo/addons/sale/models/sale_order.py:1237-1241
```

**Чи немає в модулі назв, яких не існує.** Зручно після написання коду й під час переходу на нову версію Odoo:

```bash
om-struct check my_module
```

```text
my_module: 1 problem in 1 fields and methods
addons/my_module/models/sale.py:8  .product_uom: sale.order.line has no product_uom; similar: product_id, product_uom_id, product_type, product_uom_qty, product_uom_readonly
```

**Для AI-агентів** є готовий [скіл](cli/README.md#для-ai-агентів): агент сам питає програму, перш ніж писати код, і
перевіряє модуль після змін, а не вгадує назви полів.

Де програма шукає Odoo й ваші модулі, усі команди та налаштування описано в [посібнику для програми](cli/README.md).

## Пакет Python

Потрібен Python 3.10 або новіший. Команда бере готовий пакет для вашого процесора, Intel/AMD чи ARM:

```bash
pip install "https://github.com/TesaLazarenko/om_struct/releases/download/v0.4.0/om_struct-0.4.0-cp310-abi3-manylinux_2_17_$(uname -m).whl"
```

```python
from om_struct import Project

project = Project("/src/odoo", ["/src/my_addons"])
view = project.snapshot().view("sale_stock")
order = view.model("sale.order")

field = order.field("partner_id")
print(field.kind, field.comodel)  # many2one res.partner
print(field.argument("string"))  # Customer

for step in order.method("_prepare_invoice").definitions:
    print(step.owner.qualified_name, step.extent)  # клас, файл і рядки
```

Усі об'єкти, готові приклади й збірку для інших систем описано в [посібнику для Python](python/README.md).

## Крейт Rust

Крейт не опубліковано на crates.io, тому залежність указує на репозиторій:

```toml
[dependencies]
om_struct = { git = "https://github.com/TesaLazarenko/om_struct.git" }
```

```rust,no_run
use om_struct::{Lookup, Project};

fn main() -> Result<(), om_struct::Error> {
    let snapshot = Project::open("/src/odoo", ["/src/my_addons"])?.snapshot();
    let view = snapshot.view("sale_stock")?;

    if let Lookup::Found(order) = view.model("sale.order") {
        match order.method("_prepare_invoice") {
            Lookup::Found(method) => {
                println!("{}", method.signature());
                for step in method.definitions() {
                    println!("{} {}", step.owner().qualified_name(), step.location());
                }
            }
            Lookup::Absent => println!("такого методу немає"),
            Lookup::Unknown(gaps) => println!("не можна сказати: {gaps:?}"),
        }
    }
    Ok(())
}
```

Опис усіх типів відкриває `cargo doc --open`. Більші приклади лежать в [examples/](examples).

## Як влаштована бібліотека

Це стосується і Python, і Rust.

```mermaid
flowchart LR
    P["Project<br/>де лежать сорці"] --> S["Snapshot<br/>усі модулі в цю мить"]
    S --> V["View<br/>що бачить один модуль"]
    V --> M["Model"]
    M --> F["Field"]
    M --> D["Method"]
```

Той самий `sale.order` у різних модулів різний, тому про модель завжди питають через `View` конкретного модуля.
`view_all()` показує всі доступні модулі разом.

## Три відповіді замість двох

На питання «чи є таке поле, метод або модель» бібліотека дає одну з трьох відповідей:

| Rust | Python | Що означає | Що робити |
|---|---|---|---|
| `Lookup::Found` | `Status.FOUND` | є | користуватися |
| `Lookup::Absent` | `Status.ABSENT` | немає | можна показувати помилку |
| `Lookup::Unknown` | `Status.UNKNOWN` | сказати не можна, причини додано | мовчати або показати причину |

«Невідомо» буває, коли бракує модуля з `depends`, у файлі синтаксична помилка, назву моделі обчислює код або поле
могли створити в базі (`x_…`).

## Чого `om_struct` не робить

- Не виводить типів даних: це справа mypy та подібних інструментів.
- Не читає XML, JavaScript і прав доступу.
- Не знає, які модулі встановлено в базі: погляд модуля це він сам і його залежності.
- Не бачить класів, створених у функціях або через `type(…)`.
- Показує сигнатуру такою, як її написано; декоратор може її змінити.

Рідкісні форми коду, які читаються неточно, перелічено в [архітектурі](docs/architecture.md#11-відомі-межі).

## Чому цьому можна вірити

Тести складають класи **справжньої** Odoo 17-20 і порівнюють їх з відповідями бібліотеки: порядок класів, поля,
сигнатури методів, параметри полів і рядки у файлах. Те саме зроблено з усіма модулями OCA гілки 19.0. Розбіжностей
немає, крім кількох названих винятків; числа є в [архітектурі](docs/architecture.md#3-як-це-перевірено).

Звірка зі справжньою Odoo й тести пакета Python ідуть на Linux. На macOS нічого не перевіряється, Windows не
підтримується.

## Документація

| Документ | Про що |
|---|---|
| [Посібник для Python](python/README.md) | об'єкти пакета, приклади, часті помилки |
| [Програма `om-struct`](cli/README.md) | установлення, команди, перевірка модуля, AI-агенти |
| [Архітектура](docs/architecture.md) | правила Odoo, які відтворює бібліотека, API для Rust, відомі межі |
| [Звірка зі справжньою Odoo](tests/oracle/README.md) | як запустити порівняння в себе |

## Розробка

Після кожної зміни, близько секунди тестів:

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

Після зміни пакета Python чи того, що він віддає (потрібен [uv](https://docs.astral.sh/uv/)):

```bash
cd python && uv run pytest
```

Пакет перебудовується сам після зміни коду на Rust. Тести йдуть паралельно; `-n 0` запускає їх по одному, наприклад
щоб налагоджувати. Порівняння з командою `structure` Odoo пропускаються, доки `OM_STRUCT_ODOO_SOURCES` не вказує на
каталог із клонами Odoo.

Після зміни правил, за якими бібліотека читає код, і перед випуском запустіть
[звірку зі справжньою Odoo](tests/oracle/README.md).

### Новий випуск

1. Підніміть `version` у `Cargo.toml`, ту саму версію впишіть у команди `pip install` в `README` і `python/README` обома
   мовами (тест нагадає) і закомітьте зміну разом з `Cargo.lock`.
2. Поставте тег із тією самою версією, наприклад `v0.3.3`, і запуште його.

GitHub Actions перевірить код, збере пакети Python і програму `om-struct` для Linux, прожене на них тести й додасть їх
до нового випуску разом з поясненням з `.github/release-notes.md`, який файл кому потрібен. Якщо щось не пройшло,
випуску не буде. Спробувати збірку без випуску можна на вкладці Actions: Release → Run workflow.

## Ліцензія

[Apache-2.0](LICENSE). Ліцензії сторонніх крейтів, які входять у готовий пакет, зібрано в
[LICENSE-THIRD-PARTY](python/LICENSE-THIRD-PARTY), а тих, що входять у програму, у
[такому самому файлі](cli/LICENSE-THIRD-PARTY) поруч із нею.
