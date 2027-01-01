# om-struct

**Українська** | [English](README.en.md)

Програма для термінала, яка відповідає, з чого складаються моделі Odoo: які поля й методи має модель, хто їх додав чи
перевизначив, у якому порядку працює `super()`, хто має доступ до моделі та її записів і де це написано. Вона читає самі
сорці, тож Odoo, база даних і Python не потрібні. Підтримуються Odoo 17.0, 18.0, 19.0 і 20.0.

Нею зручно користуватися і людині, і AI-агенту, який пише модулі. Команда `check` знаходить у модулі назви полів,
методів, моделей і груп, яких у цій версії Odoo немає, та помилки у файлах прав.

Коли вона стане в пригоді:

- **Перевизначаєте метод** і хочете знати, хто ще його змінює, у якому порядку і з якими аргументами.
- **Пишете `depends`, `related` чи домен** і не певні, чи є таке поле і чи бачить його ваш модуль.
- **Налаштовуєте права** або шукаєте, звідки взявся `AccessError`: що дозволено групі й за яким записом.
- **Переносите модуль на нову версію Odoo** і шукаєте назви, які зникли або змінилися.
- **Пише код AI-агент**, і ви не хочете, щоб він вгадував назви полів.

Пошук по тексту на це не відповідає: він не знає, від чого залежить ваш модуль, які класи складають модель і в якому
порядку вони викликаються.

Ті самі відповіді у своєму коді на Python чи Rust дає [бібліотека](../README.md).

- [Установлення](#установлення)
- [Де лежать Odoo й модулі](#де-лежать-odoo-й-модулі)
- [Команди](#команди)
- [Групи й права](#групи-й-права)
- [Перевірка модуля](#перевірка-модуля)
- [Для AI-агентів](#для-ai-агентів)

## Установлення

Програма — один файл для Linux, який працює в будь-якому дистрибутиві.

Команда сама бере файл для вашого процесора, Intel/AMD (`x86_64`) чи ARM (`aarch64`):

```bash
curl -fL --create-dirs -o ~/.local/bin/om-struct "https://github.com/TesaLazarenko/om_struct/releases/latest/download/om-struct-linux-$(uname -m)" && chmod +x ~/.local/bin/om-struct
```

Якщо термінал відповідає `command not found`, каталогу `~/.local/bin` ще немає в `PATH`: увійдіть у систему заново або
виконайте `export PATH="$HOME/.local/bin:$PATH"`.

Щоб оновити програму, запустіть ту саму команду ще раз; щоб видалити, видаліть файл. Контрольні суми лежать у випуску у
файлі `om-struct-SHA256SUMS`.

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
| `odoo` | каталог, у якому є `odoo/release.py`: клон репозиторію Odoo або `site-packages` |
| `addons` | список каталогів, **у яких лежать** ваші модулі, а не самі модулі. Модулі самої Odoo додаються без запису |
| `threads` | необов'язково: скільки потоків можуть працювати одночасно, від 1. Без цього ключа їх удвічі менше, ніж процесорів, але щонайменше один |

Перевірте, що знайшлися й Odoo, і ваш модуль; у відповіді будуть його залежності та моделі:

```bash
om-struct module my_module
```

Відносні шляхи рахуються від цього файла, `~` — домашній каталог. Програма шукає файл у поточному каталозі й вище.

Те саме можна вказати в команді: `--odoo КАТАЛОГ`, `--addons КАТАЛОГ` і `--threads 4`. Параметр діє замість запису у
файлі, тому для кількох каталогів повторіть `--addons` для кожного.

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
| `om-struct access sale.order` | хто може читати, змінювати, створювати й видаляти записи моделі та які саме |
| `om-struct access sale.order --group ГРУПА` | що може користувач із цією групою; для кількох груп повторіть `--group` |
| `om-struct access sale.order margin` | хто бачить поле |
| `om-struct access --from sale_stock` | усі права, які пише модуль |
| `om-struct group` | усі групи, по рядку на кожну |
| `om-struct group base.group_user` | що група включає, що дозволяє й показує, хто включає її |
| `om-struct module sale_stock` | залежності модуля, які моделі й групи він додає чи розширює |
| `om-struct field --from sale_stock` | усі поля, які пише модуль, в усіх моделях |
| `om-struct find warehouse` | моделі, поля, методи й групи з цим текстом у назві |
| `om-struct check my_module` | назви, яких не існує, несумісні перевизначення й помилки в правах |
| `om-struct check` | те саме для всіх ваших модулів у поточному каталозі, наприклад у CI |

| Параметр | Що робить |
|---|---|
| `-m МОДУЛЬ` | назва модуля або шлях до його каталогу; відповідає так, як модель бачить цей модуль: лише він і його залежності. Без нього береться модуль поточного каталогу, а якщо каталог не в модулі, усі модулі |
| `--from МОДУЛЬ` | лише те, що написано в цьому модулі |
| `--group ГРУПА` | в `access`: зовнішній id групи, яку має користувач; можна повторювати |
| `--code` | додає код названих полів і методів |
| `--unchecked` | у `check`: показує й решту місць, які не вдалося перевірити |

Приклад для Odoo 19:

```bash
om-struct method sale.order _action_confirm -m sale_stock
```

```text
sale.order._action_confirm(self), seen from sale_stock
defined in, the first is called first:
  sale_stock  /src/odoo/addons/sale_stock/models/sale_order.py:219-221
  sale  /src/odoo/addons/sale/models/sale_order.py:1237-1241
```

У списках `[sale_stock > sale]` означає, що `sale_stock` змінює написане в `sale`. Відповідь ніколи не обрізається. Якщо
її обрізає термінал, додайте `--from`, скористайтеся `grep` або запишіть її у файл.

| Код завершення | Що означає |
|---|---|
| 0 | відповідь є, зокрема «такої назви немає» |
| 1 | `check` знайшов помилки або не зміг перевірити модуль повністю |
| 2 | неправильна команда чи налаштування, пояснення йде в stderr |

Повна довідка: `om-struct help`.

## Групи й права

```bash
om-struct access crm.lead -m crm
```

Відповідь перелічує все, що вирішує доступ до моделі: дозволи, правила груп, обмеження для всіх і поля, видимі лише
деяким групам. Біля кожного рядка стоїть зовнішній id і місце у файлі. Тут же готовий `model_id` для вашого CSV.

З `--group` ви отримуєте висновок: що може користувач, який має саме ці групи й усі включені в них.

```bash
om-struct access crm.lead --group sales_team.group_sale_salesman -m crm
```

```text
crm.lead  access of sales_team.group_sale_salesman, seen from crm
with the implied base.group_no_one, base.group_user

read write create  yes, only some records
  grants, one is enough:
    read write create  sales_team.group_sale_salesman  crm.access_crm_lead  /src/odoo/addons/crm/security/ir.model.access.csv:3-3
  rules of groups, a record needs one of them:
    read write create unlink  sales_team.group_sale_salesman  only ['|',('user_id','=',user.id),('user_id','=',False)]  crm.crm_rule_personal_lead  /src/odoo/addons/crm/security/crm_security.xml:19-24
  restrictions for everyone, a record needs all of them:
    read write create unlink  only [('company_id', 'in', company_ids + [False])]  crm.crm_lead_company_rule  /src/odoo/addons/crm/security/crm_security.xml:26-30

unlink  no, granted to sales_team.group_sale_manager
```

- **`yes, only some records`** означає, що модель відкрита, а які саме записи видно, кажуть домени нижче.
- **`no, granted to …`** називає групи, які цю дію відкривають, самі або разом із названими. Якщо однієї групи мало,
  відповідь перелічує моделі й групи для кожної: `a user needs a group for each`.
- Кожен користувач Odoo належить до однієї з груп `base.group_user`, `base.group_portal` або `base.group_public`. Якщо
  ваша група жодної з них не включає, програма попросить додати потрібну ще одним `--group`.
- **Поля.** Окреме поле питають за назвою: `om-struct access sale.order margin --group …`. Відповідь показує й вигляди,
  де поле видно не всім через `groups`: у самому вигляді його тоді немає, хоча прочитати його можна.
- **`decided in code too`** і **`not certain`** показують місця, де доступ вирішує ще й код: перевизначений
  `_check_access`, `create` чи `write`, які кидають `AccessError` самі або в методі, який викликають, `_search`, який
  шукає суперкористувачеві більше, обчислений домен, хук установлення. Подивіться на ці рядки самі. Якщо дію
  дозволено, але про неї вирішує ще й код, висновок закінчується на `but code decides too`.
- **`switched by code`** це записи, які функція вмикає або вимикає під час роботи.

`om-struct group base.group_user` показує групу з другого боку: що вона включає, хто включає її, які дозволи, правила й
поля вона має. Далі йдуть місця, де групу названо: меню, серверні дії, вигляди, користувачі з файлів даних і код. Біля
рядка вигляду стоїть елемент, наприклад `40 button action_lock`, `hides` означає, що групі його не видно, а
`takes it from`, що спадкоємець вигляду прибирає групу з `groups` елемента. З цього видно, що ще зміниться, коли дати
групу користувачеві. Відповіді описують модулі одразу після встановлення, без змін, зроблених у налаштуваннях бази.

## Перевірка модуля

```bash
om-struct check my_module
```

```text
my_module: 2 problems in 30 fields and methods and 4 access records, 1 name to check by hand
addons/my_module/models/sale.py:38  .rounding: uom.uom has no rounding; similar: round
addons/my_module/security/ir.model.access.csv:3  group_id:id: no group sales_team.group_sale_salesmen; similar: sales_team.group_sale_salesman, sales_team.group_sale_manager, sales_team.group_sale_salesman_all_leads
check by hand, the model is not evident and nothing in sight has the name:
addons/my_module/models/zone.py:21  user.groups_id; similar: group_id, group_ids
not checked, the model is not evident but the name exists elsewhere: 2, listed by om-struct check my_module --unchecked
never checked: tests, names of arguments in overrides, views and files of data except names of groups and access rights
```

- **Помилки** — це назви, яких справді немає: в аргументах полів, декораторах, коді методів, контролерів і функцій, у
  доменах, списках полів і ключах `create` та `write`, написаних просто у виклику, а також у `_order`, `_rec_name` та
  `_inherits`. Сюди входять і перевизначення, які не приймають аргументів попереднього методу, і хибні виклики
  `super()`. Якщо назву додає інший модуль, відповідь каже який.
- **У файлах прав** `check` знаходить моделі без жодного дозволу, групи й поля в доменах, яких немає, хибні `model_id`
  та операції, групу, на яку посилаються до її створення, дозвіл для всіх разом з відвідувачами сайту, групу, що включає
  дві взаємно виключні, файл, забутий у `data` маніфесту, зміну групи чи правила іншого модуля, яких там немає, і записи
  моделей іншої версії Odoo. Сюди входять і порожні обов'язкові поля, повторений id, рядок CSV, у якому комірок більше
  або менше, ніж у заголовку, колонки `group_id` і `model_id` без `:id` та значення, яких Odoo не прийме.
- **У доменах прав** він перевіряє назви (`uid` там немає, є `user.id`), поля користувача, оператори, кількість умов
  після `&`, `|` та `!` і частини кожної умови.
- **Групи, яких немає,** `check` шукає також у меню, діях, виглядах і викликах `has_group` у Python та JavaScript: Odoo
  про таку помилку мовчить, а кнопка чи перевірка просто не працює. Те саме з `has_group` у доменах прав і з групою,
  названою без модуля: `group_user` замість `base.group_user`.
- **Модель значення** `check` визначає за самим кодом: `self`, `cls`, `env['res.partner']`, поля, цикли, зокрема через
  `enumerate` і `zip`, змінні та анотації типів параметрів, результатів і змінних: `order: SaleOrder`, `-> Self`,
  `list[SaleOrder]`, `env: Environment`. У `env[назва]`, де модель стане відома лише під час роботи, він знає те, що
  має кожна модель. Об'єкти інших пакетів і звичайних класів він упізнає за імпортом та анотацією й записами не вважає.
- **Перевірити вручну** треба там, де з коду не видно моделі, наприклад коли `user` — параметр методу, а такої назви
  ніде немає. Часто це об'єкти сторонніх бібліотек, але саме тут ховаються назви зі старої версії Odoo. На код
  завершення вони не впливають. Анотація типу прибирає сумнів. У контролерах і функціях поза моделями такі місця не показуються.
- Якщо бракує залежності або файл не вдалося розібрати, відповідь починається з `not fully checked` і причини. Частину
  помилок тоді не видно, тож спершу усуньте причину, наприклад додайте каталог із потрібним модулем до `addons`.

Коли метод сам перевіряє, чи є назва або чи встановлено модуль (`hasattr`, `'x' in self._fields`,
`_get('stock').state`), `check` йому вірить.

`check` читає Python-код і права модуля; разом із ним запускайте й тести. У самій Odoo 17-20 він знаходить приблизно
100-140 помилок на версію: здебільшого це код, який спирається на модуль поза `depends`, але є й справжні хиби.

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
  override a field or a method, or write access rights, instead of searching the sources; start with `om-struct help`.
- After every change of Python code or access rights run `om-struct check MODULE`. Look also at the names to check by hand.
```

Усю інструкцію агент прочитає з `om-struct help`. У Claude Code, щоб він не питав дозволу щоразу, додайте
`Bash(om-struct *)` у `permissions.allow`.

У невеликих дослідах з моделями Claude на Odoo 20 слабша модель (Haiku) з програмою відповідала на точні питання про
моделі вдвічі швидше, а сильніша (Sonnet) майже так само швидко, як без неї. Правильність відповідей була однакова.

Інший дослід: Haiku, невеликий модуль для Odoo 19 з двома навмисними помилками, 40 завдань із Python. Без скіла агент
повністю впорався з 14, зі скілом з 36. Найбільша різниця була там, де просили про щось одне: другу помилку поруч він
помічав, лише коли запускав програму.

## Ліцензія

[Apache-2.0](../LICENSE). Ліцензії коду, який входить у готовий файл, друкує `om-struct --licenses`; вони ж лежать у
[LICENSE-THIRD-PARTY](LICENSE-THIRD-PARTY).
