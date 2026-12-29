# om_struct

**Українська** | [English](README.en.md)

Структура моделей Odoo з самих сорців: без запуску Odoo й без бази даних.

Модель в Odoo складається з класів, розкиданих по багатьох модулях. `om_struct` читає сорці Odoo й ваші модулі та
відповідає, що вийде в підсумку:

- які поля й методи має модель, якщо дивитися з вибраного модуля;
- які аргументи приймає метод і з якими параметрами оголошено поле;
- хто їх додав, хто перевизначив і в якому порядку працює `super()`;
- у якому файлі й на яких рядках це написано.

Наслідування рахується за правилами Odoo (`_inherit`, `_inherits`, порядок завантаження модулів). Бібліотека придатна
для лінтерів, плагінів mypy, редакторів, перевірок у CI та генераторів документації.

Підтримуються Odoo 17.0, 18.0, 19.0 і 20.0. Є крейт для Rust, пакет для Python і програма для термінала
[`om-struct`](cli/README.md).

## Швидкий старт

Потрібні [Rust](https://rustup.rs) (потрібну версію `rustup` завантажить сам) і сорці Odoo.

```bash
git clone https://github.com/TesaLazarenko/om_struct.git
```

```bash
cd om_struct
```

Хто визначає метод `_prepare_invoice` моделі `sale.order`, якщо дивитися з модуля `sale_stock`:

```bash
cargo run --release --example show -- --odoo /src/odoo --module sale_stock sale.order _prepare_invoice
```

```text
      odoo.addons.sale_stock.models.sale_order.SaleOrder (self)  /src/odoo/addons/sale_stock/models/sale_order.py:304
      odoo.addons.sale.models.sale_order.SaleOrder (self)  /src/odoo/addons/sale/models/sale_order.py:1417
```

Перший рядок це визначення, яке викликається. Кожне наступне отримує керування через `super()`.

| Аргумент | Що вказати |
|---|---|
| `--odoo` | каталог, у якому лежить пакет `odoo`: клон репозиторію Odoo або `site-packages`. Стандартні модулі додаються самі |
| `--addons` | каталог, **у якому лежать** ваші модулі, а не сам модуль. Можна повторити кілька разів |
| `--module` | модуль, з погляду якого відповідати: він сам і все, від чого він залежить |
| `--source` | надрукувати ще й код кожного визначення |
| модель | наприклад `sale.order`. Без неї друкується список моделей |
| поле або метод | без нього друкуються всі класи, поля й методи моделі |

## Програма `om-struct`

Відповідає на ті самі питання в терміналі й перевіряє, чи немає в модулі неіснуючих назв. Це один файл для Linux, зручний
і людині, і AI-агенту:

```bash
om-struct check my_module
```

Як установити й користуватися, описано в [посібнику для програми](cli/README.md).

## Python

Потрібен Python 3.10 або новіший. [Випуски](https://github.com/TesaLazarenko/om_struct/releases) після `v0.3.2` мають готові пакети
для Linux; зібрати пакет самому можна з клону, для цього потрібен Rust:

```bash
pip install ./python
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

Далі: [посібник для Python](python/README.md) з описом усіх об'єктів і готовими прикладами.

## Rust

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

## З чим ви працюєте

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

## Чого бібліотека не робить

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

1. Підніміть `version` у `Cargo.toml` і закомітьте зміну разом з `Cargo.lock`.
2. Поставте тег із тією самою версією, наприклад `v0.3.3`, і запуште його.

GitHub Actions перевірить код, збере пакети Python і програму `om-struct` для Linux, прожене на них тести й додасть їх до
нового випуску. Якщо щось не пройшло, випуску не буде. Спробувати збірку без випуску можна на вкладці Actions: Release → Run workflow.

## Ліцензія

[Apache-2.0](LICENSE). Ліцензії сторонніх крейтів, які входять у готовий пакет, зібрано в
[LICENSE-THIRD-PARTY](python/LICENSE-THIRD-PARTY), а тих, що входять у програму, у
[такому самому файлі](cli/LICENSE-THIRD-PARTY) поруч із нею.
