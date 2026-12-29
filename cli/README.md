# om-struct

**Українська** | [English](README.en.md)

Програма для термінала, яка відповідає, з чого складаються моделі Odoo: які поля й методи має модель, хто їх додав чи
перевизначив, у якому порядку працює `super()` і де це написано. Вона читає самі сорці, тож Odoo, база даних і Python
не потрібні. Підтримуються Odoo 17.0, 18.0, 19.0 і 20.0.

Нею зручно користуватися і людині, і AI-агенту, який пише модулі. Команда `check` знаходить у модулі назви полів,
методів і моделей, яких у цій версії Odoo немає.

Коли вона стане в пригоді:

- **Перевизначаєте метод** і хочете знати, хто ще його змінює, у якому порядку і з якими аргументами.
- **Пишете `depends`, `related` чи домен** і не певні, чи є таке поле і чи бачить його ваш модуль.
- **Переносите модуль на нову версію Odoo** і шукаєте назви, які зникли або змінилися.
- **Пише код AI-агент**, і ви не хочете, щоб він вгадував назви полів.

Пошук по тексту на це не відповідає: він не знає, від чого залежить ваш модуль, які класи складають модель і в якому
порядку вони викликаються.

- [Установлення](#установлення)
- [Де лежать Odoo й модулі](#де-лежать-odoo-й-модулі)
- [Команди](#команди)
- [Перевірка модуля](#перевірка-модуля)
- [Для AI-агентів](#для-ai-агентів)
- [Чого програма не робить](#чого-програма-не-робить)

## Установлення

Програма це один файл для Linux, який працює в будь-якому дистрибутиві. Він є у випусках, починаючи з `v0.4.0`.

Команда сама бере файл для вашого процесора, Intel/AMD (`x86_64`) чи ARM (`aarch64`):

```bash
curl -fL --create-dirs -o ~/.local/bin/om-struct "https://github.com/TesaLazarenko/om_struct/releases/latest/download/om-struct-linux-$(uname -m)" && chmod +x ~/.local/bin/om-struct
```

Тека `~/.local/bin` має бути в `PATH`. Щоб оновити програму, запустіть ту саму команду ще раз; щоб видалити, видаліть
файл. Контрольні суми лежать у випуску у файлі `om-struct-SHA256SUMS`.

Зібрати самому можна з [Rust](https://rustup.rs):

```bash
cargo install --locked --git https://github.com/TesaLazarenko/om_struct.git om_struct_cli
```

## Де лежать Odoo й модулі

Створіть у корені свого проєкту файл `om-struct.toml`:

```toml
odoo = "../odoo"
addons = ["addons"]
```

| Ключ | Що вказати |
|---|---|
| `odoo` | тека, у якій є `odoo/release.py`: клон репозиторію Odoo або `site-packages` |
| `addons` | список тек, **у яких лежать** ваші модулі, а не самі модулі. Модулі самої Odoo додаються без запису |

Перевірте, що все знайшлося:

```bash
om-struct model sale.order
```

Відносні шляхи рахуються від цього файла, `~` це домашня тека. Програма шукає файл у поточній теці й вище. Замість
нього або поверх нього можна вказати `--odoo ТЕКА` і `--addons ТЕКА` (кілька разів).

## Команди

Назвіть модель, щоб отримати список, або поле чи метод, щоб отримати все про нього.

| Команда | Що показує |
|---|---|
| `om-struct model sale.order` | класи моделі в порядку `super()`, з файлами |
| `om-struct field sale.order` | усі поля, по рядку на кожне |
| `om-struct field sale.order partner_id` | тип, остаточні параметри й усі визначення поля |
| `om-struct field sale.order partner_id.country_id.code` | те саме в кінці шляху; називає хибний крок |
| `om-struct method sale.order` | усі методи, по рядку на кожен |
| `om-struct method sale.order write` | аргументи, декоратори й усі визначення в порядку `super()` |
| `om-struct module sale_stock` | залежності модуля і які моделі він додає чи розширює |
| `om-struct field --from sale_stock` | усі поля, які пише модуль, в усіх моделях |
| `om-struct find warehouse` | моделі, поля й методи з цим текстом у назві |
| `om-struct check my_module` | назви, яких не існує, і несумісні перевизначення |

| Параметр | Що робить |
|---|---|
| `-m МОДУЛЬ` | назва модуля або шлях до його теки; відповідає так, як модель бачить цей модуль: лише він і його залежності. Без нього береться модуль поточної теки, а якщо тека не в модулі, усі модулі |
| `--from МОДУЛЬ` | лише те, що написано в цьому модулі |
| `--code` | додає код названих полів і методів |
| `--unchecked` | у `check`: показує й решту місць, які не вдалося перевірити |

Приклад:

```bash
om-struct method sale.order _action_confirm -m sale_stock
```

```text
sale.order._action_confirm(self), seen from sale_stock
defined in, the first is called first:
  sale_stock  /src/odoo/addons/sale_stock/models/sale_order.py:204-207
  sale  /src/odoo/addons/sale/models/sale_order.py:1678-1679
```

У списках `[sale_stock > sale]` означає, що `sale_stock` змінює написане в `sale`. Відповідь ніколи не обрізається. Якщо
її обрізає термінал, додайте `--from`, скористайтеся `grep` або запишіть її у файл.

| Код завершення | Що означає |
|---|---|
| 0 | відповідь є, зокрема «такої назви немає» |
| 1 | `check` знайшов помилки або не зміг перевірити модуль повністю |
| 2 | неправильна команда чи налаштування, пояснення йде в stderr |

Повна довідка: `om-struct help`.

## Перевірка модуля

```bash
om-struct check my_module
```

```text
my_module: 1 problem in 30 fields and methods, 1 name to check by hand
addons/my_module/models/sale.py:38  .rounding: uom.uom has no rounding; similar: round
check by hand, the model is not evident and nothing in sight has the name:
addons/my_module/models/zone.py:21  user.groups_id; similar: group_id, group_ids
not checked, the model is not evident but the name exists elsewhere: 2, listed by om-struct check my_module --unchecked
never checked: tests, names of arguments in overrides, views and data files
```

- **Помилки** це назви, яких справді немає: в аргументах полів, декораторах, коді методів, контролерів і функцій, у
  доменах, списках полів і ключах `create` та `write`, написаних просто у виклику, а також у `_order`, `_rec_name` та
  `_inherits`. Сюди входять і перевизначення, які не приймають аргументів попереднього методу, і хибні виклики
  `super()`. Якщо назву додає інший модуль, відповідь каже який.
- **Перевірити вручну** треба там, де з коду не видно моделі, наприклад коли `user` це параметр методу, а такої назви ніде
  немає. Часто це об'єкти сторонніх бібліотек, але саме тут ховаються назви зі старої версії Odoo. На код завершення
  вони не впливають. У контролерах і функціях поза моделями такі місця не показуються.
- Якщо бракує залежності або файл не вдалося розібрати, замість «0 problems» буде `not fully checked` з причиною.

Коли метод сам перевіряє, чи є назва або чи встановлено модуль (`hasattr`, `'x' in self._fields`,
`_get('stock').state`), `check` йому вірить.

«0 problems» не означає, що модуль правильний: `check` не замінює тестів. У самій Odoo 17-20 він знаходить від 97 до 133
зауважень на версію. Здебільшого це код, який спирається на модуль поза `depends`, і справжні помилки.

## Для AI-агентів

Є готовий [скіл](skills/om-struct/SKILL.md): з нього агент знає, що програма існує, коли її питати і як читати
відповіді. Для Claude Code встановіть його так:

```bash
curl -fL --create-dirs -o ~/.claude/skills/om-struct/SKILL.md https://raw.githubusercontent.com/TesaLazarenko/om_struct/main/cli/skills/om-struct/SKILL.md
```

Щоб скіл мала вся команда, покладіть файл у `.claude/skills/om-struct/` свого проєкту. Агентам, які не підтримують
скілів, вистачить двох рядків у `AGENTS.md` або `CLAUDE.md`:

```text
- `om-struct` shows what Odoo models consist of, as a module sees them through its depends. Ask it before you use or
  override a field or a method, instead of searching the sources; start with `om-struct help`.
- After every change of a module run `om-struct check MODULE`. Look also at the names to check by hand.
```

Усю інструкцію агент прочитає з `om-struct help`. У Claude Code, щоб він не питав дозволу щоразу, додайте
`Bash(om-struct *)` у `permissions.allow`.

У невеликих дослідах з моделями Claude на Odoo 20 слабша модель (Haiku) з програмою відповідала на точні питання про
моделі вдвічі швидше, а сильніша (Sonnet) майже так само швидко, як без неї. Правильність відповідей була однакова.

Інший дослід: Haiku, невеликий модуль для Odoo 19 з двома навмисними помилками, 40 завдань із Python. Без скіла агент
повністю впорався з 14, зі скілом з 36. Найбільша різниця була там, де просили про щось одне: другу помилку поруч він
помічав, лише коли запускав програму.

## Чого програма не робить

- Не читає XML, JavaScript, прав доступу, файлів даних і тестів модулів.
- Не знає, які модулі встановлено в базі.
- Не перевіряє типів: це справа mypy.
- Не працює на Windows; для macOS готових файлів немає, і там її не перевіряли.

Для програм на Python і Rust є [бібліотека](../README.md) з тими самими відповідями.

## Ліцензія

[Apache-2.0](../LICENSE). Ліцензії коду, який входить у готовий файл, друкує `om-struct --licenses`; вони ж лежать у
[LICENSE-THIRD-PARTY](LICENSE-THIRD-PARTY).
