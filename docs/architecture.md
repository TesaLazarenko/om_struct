# Архітектура `om_struct`

Друга редакція, 2026-12-26. Назва скорочує «Odoo module structure». Коду бібліотеки ще немає. Тут описано, **що** і
**чому** будуємо; порядок роботи з перевіркою кожного кроку є в [plan.md](plan.md).

Джерела: «№N» це [звіт N](research/README.md), **[А]** це перевірка архітектора запуском, **[П]** це перевірка плану
перед початком роботи, описана в [звіті 11](research/11-plan-review.md).

## 1. Що будуємо

Бібліотека отримує сорці Odoo й каталоги addons і, не запускаючи Odoo й не маючи бази, відповідає, з чого складається
модель з погляду вибраного модуля: які поля й методи вона має, з якими аргументами, хто їх додав або перевизначив і де
це у файлах. Нею користуються двома способами: як крейтом Rust і як пакетом Python.

| Чого хоче користувач | Чим відповідаємо | Етап |
|---|---|---|
| Структура моделі з наслідуванням Odoo, а не Python | `view.model("sale.order")`, `linearization()` | 1 |
| Які є поля й методи | `fields()`, `methods()`, `field(…)`, `method(…)` | 1 |
| Які аргументи приймає метод | `signature()` | 1 |
| Де це у файлах | `location()` кожного визначення | 1 |
| Вказати модуль і всі addons, у яких він живе | `Project::open(odoo, addons)`, `snapshot.view("мій_модуль")` | 1 |
| Крейт для проєктів Rust | пакет `om_struct` | 1 |
| Бібліотека для Python | той самий рушій, модуль Python `om_struct` | 2 |
| Плагін mypy міг би підказати, чи є поле або метод | `Lookup` з трьома відповідями, `comodel`, відбитки | 2 |
| Параметри полів | злиті аргументи: `compute`, `selection`, `store`… | 3 |

**Поза межами:** XML, CSV, JavaScript, групи й права, маршрути, OCA й enterprise як обов'язкова умова. Типів даних не
виводимо. Це не LSP і не лінтер: бібліотека віддає структуру й список того, чого не змогла прочитати, а правила
належать споживачам.

**Чого у файлах немає:** які модулі встановлено, поля з бази й Studio (`x_…`), підміна методів під час роботи.

## 2. Головні рішення

1. **Одне ядро на Rust** і тонка прив'язка PyO3. Про mypy ядро нічого не знає.
2. **Три шари:** факти файла → знімок усіх модулів → погляд модуля. Дерево розбору відразу викидається.
3. **Відповідь завжди з погляду набору модулів:** модуль з усіма його `depends`, або всі доступні модулі разом для
   пошуку.
4. **Список визначень спільний, порядок успадкування рахується заново для кожного погляду.**
5. **Три відповіді:** «є», «немає», «невідомо, бо…». Помилку споживач показує лише на «немає».
6. **Сорці Odoo обов'язкові.** Без них немає ні `BaseModel`, ні модуля `base`, від якого успадковує кожна модель, тож
   майже кожна відповідь була б «невідомо». Класи ORM читаються з цих сорців, а не вбудовуються.
7. **Без salsa, дискового кешу, потоків і лінивих кешів,** доки замір на справжньому споживачі не покаже потреби.
8. **Правильність перевіряє сама Odoo:** її класи збираються без бази, результат порівнюється з нашим.

## 3. Надійність у числах

Усі числа з Odoo community 17-20. Їх отримали прототипи на Python; ядро на Rust мусить їх відтворити.

| Що | Результат порівняння зі справжнім кодом Odoo |
|---|---|
| Порядок модулів | повний збіг: 609 / 656 / 669 / 668 модулів (№2) |
| Порядок успадкування | усі 2602 погляди модулів, 738 303 пари «погляд, модель», 0 розбіжностей **[П]** |
| Назви полів, зокрема службові й через `_inherits` | 13 082 434 поля в усіх поглядах, 0 розбіжностей **[П]** |
| Звідки прийшло делеговане поле | 1 068 259 полів, 0 розбіжностей **[П]** |
| Сигнатури методів | 86 546 з 86 613; решта 67 під одним декоратором `handle_demo` **[А]** |
| Злиті аргументи полів | 1588 з 1618 перевизначених полів; різниця лише в `digits`, `sanitize*`, `translate`, `attachment`, `company_dependent` **[А]** |

Поза порівнянням лишилися моделі, чию назву обчислює код: 29 / 17 / 17 / 0, майже всі тестові. Для них бібліотека
відповідає «невідомо», а не «немає».

## 4. Конвеєр і шари

```mermaid
flowchart TD
    A["Сорці Odoo + каталоги addons"] --> B["Project: маніфести, версія, порядок модулів"]
    B --> C["FileFacts: факти одного файла"]
    C --> D["Snapshot: усі визначення в глобальному порядку"]
    D --> E["View: модуль з depends, порядок успадкування, таблиці членів"]
    E --> F["Крейт Rust"]
    E --> G["Пакет Python"]
```

| Шар | Від чого залежить | Ціна, Odoo 20, один потік **[А]** |
|---|---|---|
| `Project` | каталоги, маніфести, версія Odoo | ~120 мс на 669 модулів |
| `FileFacts` | **лише вміст файла** | медіана 0,016 мс, найгірший 3,5 мс |
| `Snapshot` | усі факти, порядок, версія | ~20 мс |
| `View` | знімок і набір модулів | ~1 мс для `sale`, 8 мс для всіх модулів |

Повний старт займає близько 1,1 с на одному потоці з теплим кешем диска.

Межі шарів:

- **У фактах файла немає нічого, виведеного з інших файлів або з версії Odoo.** `_inherit = ['x']` без `_name` у 17-18
  розширює `x`, а у 19-20 створює нову модель: факт зберігає написане, рішення приймає `Snapshot`.
- **Правила версій зібрані в `rules`.** Решта коду версію не перевіряє.
- **Типи ruff не виходять за `syntax`.** Цей шар приймає текст, а не шлях.

## 5. Правила Odoo

Це перелік усього, що ядро мусить відтворити. Псевдокод є у звітах, тут лише рішення.

### 5.1. Корені й модулі

- `odoo` це каталог, у якому лежить пакет `odoo/` з `release.py`. Так виглядає і клон (`/src/odoo`), і встановлений
  пакет (`/usr/lib/python3/dist-packages`). Версія береться з `release.py`; крім 17.0, 18.0, 19.0 і 20.0 відкриття дає
  помилку.
- Порядок коренів: `<odoo>/odoo/addons`, каталоги користувача в його порядку, `<odoo>/addons`, якщо існує. Однойменний
  модуль береться з першого кореня, решта потрапляє в `problems()`.
- Модуль **недоступний**, якщо його немає, маніфест не читається, `installable` хибне, `version` чужої серії
  (`18.0.1.0.0` в Odoo 19), він у циклі або залежить від недоступного: таку гілку Odoo не вантажить. Погляд будується
  й для нього, якщо маніфест прочитано. Коли недоступна **залежність**, погляд має `UnavailableModule`; коли лише сам
  модуль вимкнено, погляд повний, а причина стоїть у `problems()`.
- Модуль без читабельного маніфесту погляду не має: `view()` повертає помилку з місцем. Приклад є в користувача:
  порожній `__manifest__.py`.
- Порядок завантаження: `(глибина, назва)`; у 19-20 `test_*` стоїть одразу після останньої залежності, а порожній
  `depends` означає `['base']` (№2). У 17-18 порожній `depends` лишається порожнім, але `base` входить у кожен погляд.

### 5.2. Які класи існують і в якому порядку

- Порядок класів модуля задають імпорти від `__init__.py`, у глибину, а не назви файлів. Файл, якого ніхто не
  імпортує, не читається. Звідси ж: `tests/` і `migrations/` у структуру не входять. Тека без `__init__.py` теж є
  пакетом.
- `if TYPE_CHECKING` пропускається. У `try` читається тіло без `except ImportError`. Інший `if` на рівні модуля
  читається з обома гілками.
- Клас усередині функції в реєстр не потрапляє й ігнорується.
- `_inherit = _name` обчислюється: ім'я, присвоєне раніше в тілі того самого класу, підставляється, також усередині
  списку й ключа словника (`website` у 17-18, `_inherits = {_fiscal_decorator_model: …}` в OCA).
- `_name`, присвоєний викликом або в циклі, не обчислюється: `Gap::DynamicModel`.

### 5.3. Складання моделі

- Бази збираються в порядку завантаження, нове розширення стає першим, далі звичайний C3 Python; `base` неявно в кінці
  (№1).
- Звичайні класи Python (домішки без моделі) читаються з addons і сорців Odoo. Вбудовані `object` тощо відомі. Клас із
  pip-пакета дає `Gap::UnresolvedBase`.
- Базові класи ORM: `BaseModel`, `Model`, `AbstractModel`, `TransientModel`, у 20.0 ще `CachedModel`. Де вони лежать,
  каже мала таблиця в `rules` (`odoo/models.py` у 17-18; `odoo/orm/models.py`, `models_transient.py`,
  `models_cached.py` у 19-20). Їхні члени читає звичайний розбір.

### 5.4. Поля, яких немає в коді моделі **[П]**

- `id` і `display_name`: у 19-20 записані в `BaseModel`, їх мають усі моделі. У 17-18 їх додає метаклас, і лише
  неабстрактним моделям.
- `create_uid`, `create_date`, `write_uid`, `write_date` в усіх версіях додає метаклас класові, який **оголошує**
  неабстрактну модель (його `_name` не входить у його `_inherit`), якщо ввімкнено `_log_access`. Береться
  `_log_access` із самого класу, інакше `_auto`: власний, а як його немає, то з Python-баз; значення батьківської
  **моделі** не діють. Уже оголошене поле не замінюється.
- `ir.rule.global` у 17-19 додано через `setattr(IrRule, 'global', …)` на рівні модуля. Така форма читається як
  присвоєння в класі, так само `Клас.назва = …` (в OCA 5 разів).
- Якщо назва обчислюється, вміст класу статично не видно: `Gap::RuntimeMembers`. Ознаки: клас передано у виклик
  функції на рівні модуля або в методі є `setattr` на власному класі (`cls`, `type(self)`, назва класу).
- Службові атрибути (`env`, `pool`, `_ids`, `_fields` та ще близько десяти) є в кожної моделі; список лежить у
  `rules`.

Таке поле має ознаку `is_implicit()`, а його місце це клас, якому Odoo його додала. Тож `location()` є завжди.

### 5.5. Делегування через `_inherits` **[П]**

```text
inherits(model):                          # впорядкований словник: модель-батько -> поле
    для base в model.bases від останньої до першої:
        result.update(inherits(base) або _inherits класу)   # місце ключа старе, значення нове
    17-18: для власних полів по порядку: Many2one, не related, delegate=True -> result[comodel] = поле
fields(model):
    own = власні поля
    якщо модель не абстрактна:
        для parent, through в inherits(model): кандидат[назва] = (through, parent) для fields(parent)   # виграє останній
        додати кандидатів, яких немає в own
```

Постачальник поля залежить від погляду, тому делегування рахує `View`. Зберігається лише найближчий крок: далі
ланцюжок дає сама модель-батько. Делегуються поля, а не методи.

### 5.6. Злиття

- **Метод** це ланцюжок, викликається верхній.
- **Поле** збирає аргументи визначень знизу догори; якщо **кінцевий** тип поля не є підкласом типу якогось визначення,
  це визначення й усе зібране до нього відкидаються (№3).
- **Назва може змінити вид:** `_check_company_domain` у базі це метод, а в моделях присвоєння (20-21 раз на версію).
  Тому ланцюжок спільний для полів, методів і присвоєнь.
- `__назва` в тілі класу Python перейменовує на `_Клас__назва`; ключем у таблиці є нова назва.
- **Сигнатура віддається такою, як записано.** Декоратор без `wraps` може її змінити; таких методів 6-27 на версію,
  усі під `handle_demo`. Список декораторів віддаємо, а окремого аналізу не робимо.

## 6. «Невідомо» і на що воно діє

`Unknown` корисне лише тоді, коли не розповзається на все. Тому кожна причина має межі:

| `Gap` | Коли | Які відповіді «немає» стають «невідомо» |
|---|---|---|
| `UnavailableModule` | залежність недоступна (5.1) | усі в цьому погляді |
| `UnreadableFile` | синтаксична помилка, не UTF-8, не читається | моделі, названі в тексті файла, та їхні нащадки; для битого `__init__.py` ще й моделі з файлів його пакета; якщо тексту немає зовсім, усі в погляді |
| `DynamicModel` | обчислюється `_name`, `_inherit` або `_inherits` | лише `_name`: запит про модель, якої не знайдено; лише `_inherit` чи `_inherits`: ця модель і її нащадки; `_name` разом з `_inherit`: усі в погляді |
| `UnresolvedBase` | базовий клас Python невідомо звідки | ця модель і її нащадки |
| `RuntimeMembers` | клас доповнює код із обчисленою назвою (5.4) | ця модель і її нащадки |
| `PatchedRegistry` | модуль підміняє `odoo.orm.model_classes.*` | усі в поглядах, де є цей модуль |
| `MissingParent` | `_inherit` або `_inherits` називає модель, якої в погляді немає | ця модель і її нащадки |
| `InheritanceConflict` | цикл або немає порядку C3 | ця модель і її нащадки |
| `AbstractModelField` | службове поле (5.4) у абстрактної моделі, яка його не має | лише цей запит |
| `DatabaseField` | назва `x_…` | лише цей запит |

- **Нащадки** це моделі, які прямо чи через інші наслідують цю через `_inherit` або `_inherits` (у 17-18 і через
  `delegate=True`): битий файл `res.partner` зачіпає й `res.users`.
- `Found` завжди лишається `Found`. Чи повний ланцюжок, каже `model.gaps()`.
- `MissingParent` це найчастіша помилка автора: забутий `depends`. Модель будується з того, що є.
- Для битого файла «названі в тексті» означає рядок у лапках. `base` рахується лише в `_inherit` або `_name`, інакше
  постраждали б усі. За цим правилом один битий файл зачіпає 0,2 % моделей (медіана), а 12-14 файлів на версію понад
  90 %, бо розширюють `base`. Назва знайшлася в тексті для всіх ~15 300 визначень, крім обчислених. **[П]**
- `AbstractModelField` потрібен, бо у 17-18 абстрактні домішки пишуть `self.id` понад 100 разів на версію. **[П]**
- Усі `Gap` погляду дає `view.gaps()`; `snapshot.problems()` додатково показує те, що структурі не шкодить: однойменні
  модулі, маніфести, цикли.

Для 17 модулів користувача з усіма потрібними каталогами повністю «невідомих» поглядів 0. Якщо вказати лише теку
самого модуля, їх 9, щоразу через сусідній репозиторій; `gaps()` називає, якого модуля бракує. **[П]**

## 7. Структури даних

Ескізи. Поля закриті, доступ методами.

```rust
/// Байти UTF-8 від початку файла.
pub struct Span { start: u32, end: u32 }
/// Рядок від 1, колонка від 0 у байтах: так само рахують `ast` і mypy.
pub struct Location<'v> { path: &'v Path, span: Span, line: u32, column: u32 }

pub enum Lookup<T> { Found(T), Absent, Unknown(Vec<Gap>) }

/// Назва моделі, як її визначає клас.
pub enum ModelName { Literal(Name), Dynamic, NotAModel }

/// Кому належить клас: модулю addons чи самій Odoo (`BaseModel`, `odoo.tools`).
enum Source { Module(ModuleId), Odoo }

/// Один `class` у файлі. Від погляду не залежить.
struct Definition {
    source: Source, file: FileId, span: Span, class_name: Name,
    model: ModelName, python_bases: Vec<PythonBase>,
    inherit: Option<Vec<Name>>, inherits: Option<Vec<(Name, Name)>>,    // None: обчислюється
    members: Vec<Member>,
}
struct Member { name: Name, span: Span, implicit: bool, content: MemberContent }
pub enum MemberContent { Field(FieldFacts), Method(MethodFacts), Attribute }

pub struct FieldFacts { kind: FieldKind, arguments: Vec<Argument>, has_unpack: bool }
pub struct MethodFacts { binding: Binding, signature: Signature, decorators: Vec<Decorator> }
pub struct Signature { parameters: Vec<Parameter>, returns: Option<Name> }
pub struct Parameter { name: Name, kind: ParameterKind, default: Option<Name>, annotation: Option<Name> }

/// Модель у конкретному погляді.
struct Model {
    name: Name, kind: ModelKind,                   // Regular | Abstract | Transient
    linearization: Vec<DefinitionId>,              // перший той, кого викликають першим
    members: BTreeMap<Name, Vec<MemberId>>,        // ланцюжок у тому ж порядку; назви за абеткою
    delegated: BTreeMap<Name, Delegation>,
    gaps: Vec<Gap>,
}
pub struct Delegation { field: Name, model: Name } // через яке поле і з якої моделі
```

`Definition` і `Model` це різні речі: `sale.order` має десятки визначень, і в різних поглядах різні. `Name` це
спільний рядок (`Arc<str>`); крейт для інтернування не потрібен. Внутрішні `Id` назовні не виходять. Значення
аргументів і анотації зберігаються як текст, виразів не обчислюємо.

## 8. Публічне API

### Володіння

`Snapshot` і `View` це дешеві копії над `Arc`: `Clone + Send + Sync`, `View` тримає свій знімок. `ModuleRef<'_>`,
`DefinitionRef<'_>`, `ModelRef<'_>`, `FieldRef<'_>`, `MethodRef<'_>`, `MemberRef<'_>` це `Copy`-посилання на них. PyO3
не дозволяє класів з лайфтаймами, тому прив'язка тримає клон `View` і назву та шукає знову: близько 0,1 мкс. Публічні
`Id` і `unsafe` для цього не потрібні; перевірено макетом. **[П]**

### Rust, етап 1

```rust,example
use om_struct::{Lookup, Project};

fn show(module: &str) -> Result<(), om_struct::Error> {
    let project = Project::open("/src/odoo", ["/src/my_addons"])?;      // лише маніфести
    let snapshot = project.snapshot();                                  // читає файли
    let view = snapshot.view(module)?;                                  // модуль і його depends
    let everything = snapshot.view_all();                               // усі модулі, для пошуку

    match view.model("sale.order") {
        Lookup::Found(order) => {
            for definition in order.linearization() {
                println!("{} {}", definition.qualified_name(), definition.location());
            }
            if let Lookup::Found(method) = order.method("action_confirm") {
                println!("{}", method.signature());                     // (self)
                for step in method.definitions() {                      // у порядку super()
                    println!("{} {}", step.owner().qualified_name(), step.location());
                }
            }
        }
        Lookup::Absent => {
            if let Lookup::Found(order) = everything.model("sale.order") {
                println!("додайте в depends: {:?}", order.declared_by().map(|module| module.name()));
            }
        }
        Lookup::Unknown(gaps) => println!("не можна сказати: {gaps:?}"),
    }
    Ok(())
}
```

| Тип | Методи |
|---|---|
| `Project` | `open(odoo, addons)`, `snapshot()` |
| `Snapshot` | `view(назва)`, `view_all()`, `modules()`, `module_of(шлях)`, `definition_of("odoo.addons.sale.models.sale_order.SaleOrder")`, `problems()` |
| `View` | `model(назва)`, `models()`, `modules()`, `gaps()` |
| `ModuleRef` | `name()`, `path()`, `depends()`, `definitions()` |
| `DefinitionRef` | `module()` (`None` для класів Odoo), `model()`, `inherit()`, `inherits()`, `qualified_name()`, `location()`, `members()` |
| `ModelRef` | `name()`, `kind()`, `declared_by()`, `linearization()`, `member(назва)`, `field(назва)`, `method(назва)`, `fields()`, `methods()`, `gaps()` |
| `FieldRef` | `name()`, `kind()`, `definitions()`, `delegation()` |
| `MethodRef` | `name()`, `binding()`, `signature()`, `definitions()` |
| `MemberRef` | варіанти `Field`, `Method`, `Attribute`; `definitions()` |
| `MemberDefinitionRef` | `name()`, `owner()`, `location()`, `is_implicit()`, `content()` |

- «Хто визначає модель чи член поза `depends`» не потребує окремих методів: це той самий запит до `view_all()`.
  Останнє в `definitions()` це той, хто ввів член першим.
- `view_all()` містить усі доступні модулі (5.1), тому `UnavailableModule` не дає. `modules()` віддає лише модулі з
  прочитаним маніфестом, тож `view()` для кожного з них успішний; решта є в `problems()`.
- Метод це `def` у тілі класу, а присвоєна функція (`_str_to_monetary = _str_to_float`) це `Attribute`. `field()` і
  `method()` питають про вид, `member()` про саму назву: помилку «такого немає» треба будувати на `member()`.
- `method(назва)` знаходить і той метод, який вище перекрито присвоєнням.
- `member()` і `field()` знаходять делеговане поле; його `kind()` і `definitions()` беруться з моделі-батька.
- `module_of` приймає відносний шлях і символьне посилання. Файл під `tests/` теж належить модулю, хоча його класів у
  структурі немає.
- `fields()`, `methods()`, `models()` ідуть за абеткою, щоб вивід був сталий.

### Python, етап 2

Ті самі назви; методи без аргументів стають властивостями.

```python
from om_struct import Project, Status

project = Project("/src/odoo", ["/src/my_addons"])
view = project.snapshot().view("sale_extra")

order = view.model("sale.order")                  # Model або None
if order is not None:
    field = order.field("partner_id")             # Field або None
    if field is not None:
        place = field.definitions[0].location
        print(field.kind, field.comodel, place.path, place.line)
    method = order.method("action_confirm")
    if method is not None:
        print([(item.name, item.kind, item.default) for item in method.signature.parameters])
        print([(step.owner.qualified_name, step.location.line) for step in method.definitions])

    answer = order.lookup("total_weight")
    if answer.status is Status.ABSENT:
        print("такого немає")
    elif answer.status is Status.UNKNOWN:
        print("не можна сказати:", *answer.gaps)
```

`None` означає лише «не знайдено». Чи можна цьому вірити, каже `lookup`, і він є в обох місцях: `view.lookup(модель)`
і `model.lookup(член)`. Останній відповідає `member()` у Rust.

Етап 2 додає ще чотири речі, без яких пакет не має користі для плагіна:

| Що | Навіщо |
|---|---|
| `Field.comodel` (злите значення, з проходом через `related`; обчислене значення позначене окремо) | куди веде `order.partner_id`; без цього далі першої крапки не зайти |
| `Module.auto_install` | попередити, що поле може прийти з модуля, який установиться сам |
| `Project.fingerprint(модуль)` | дешево: назви, розміри й час зміни файлів замикання, без розбору. Каже, чи треба щось читати |
| `View.fingerprint()` і `Project.refresh()` | перший змінюється лише від зміни структури, а не від коментаря чи тіла методу; другий перечитує тільки змінені файли |

### Приклад споживача: плагін mypy

mypy не викликає хук атрибута, якщо атрибута в класі немає. **[П]** Тому про `order.nope` повідомляє сам mypy, коли
плагін через `get_customize_class_mro_hook` поставив класам порядок з `linearization`. Бібліотека потрібна там, де
назва поля це рядок:

```python
from om_struct import Status, View


def check_path(view: View, model_name: str, path: str) -> str | None:
    """Текст помилки для mapped("partner_id.nope") або None."""
    for name in path.split("."):
        model = view.model(model_name)
        if model is None:
            return None
        answer = model.lookup(name)
        if answer.status is Status.ABSENT:
            return f"{model_name} has no field {name}"
        field = model.field(name)
        if field is None or not isinstance(field.comodel, str):
            return None
        model_name = field.comodel
    return None
```

`odoo_typing` зможе замінити цим свій опис модулів і більшу частину реєстру, але не аналіз тіл методів: він лишається
плагіну.

### Приклад споживача: лінтер на Rust

```rust,example
use om_struct::{Lookup, MemberContent, ModelName, Snapshot};
use std::path::Path;

/// Методи власних модулів, чия сигнатура відрізняється від першого визначення.
fn changed_signatures(snapshot: &Snapshot, own_root: &Path) -> Result<Vec<String>, om_struct::Error> {
    let mut found = Vec::new();
    for module in snapshot.modules().filter(|module| module.path().starts_with(own_root)) {
        let view = snapshot.view(module.name())?;
        for definition in module.definitions() {
            let ModelName::Literal(name) = definition.model() else { continue };
            let Lookup::Found(model) = view.model(name) else { continue };
            for member in definition.members() {
                let MemberContent::Method(own) = member.content() else { continue };
                let Lookup::Found(method) = model.method(member.name()) else { continue };
                let Some(first) = method.definitions().last() else { continue };
                if let MemberContent::Method(original) = first.content()
                    && original.signature() != own.signature()
                {
                    found.push(format!("{} {}", member.location(), member.name()));
                }
            }
        }
    }
    Ok(found)
}
```

## 9. Розкладка й залежності

```text
Cargo.toml         # пакет ядра; з етапу 2 ще й [workspace]
src/
  lib.rs
  text.rs          # Span, Location, таблиця рядків
  syntax/          # єдине місце з `use ruff_*`: текст -> FileFacts, маніфест
  project/         # корені, маніфести, версія, порядок модулів
  rules.rs         # усі відмінності 17-20
  snapshot/        # обхід імпортів, визначення
  view/            # складання моделі, таблиці членів, делегування, Gap
examples/show.rs   # друкує модель у термінал
tests/
  fixtures/        # малі власні модулі
  oracle/dump.py   # знімає структуру зі справжньої Odoo
  oracle.rs        # порівняння, #[ignore]
python/            # етап 2: Cargo.toml, pyproject.toml, src/, python/om_struct/{__init__.py,_native.pyi,py.typed}, tests/
```

| Залежність | Навіщо | Етап |
|---|---|---|
| `ruff_python_parser` (feature `stacker`), `ruff_python_ast`, `ruff_text_size`, 0.0.25 | Python і маніфести | 1 |
| `pyo3` 0.30, збірка `maturin` 1.17 | прив'язка, лише в `python/` | 2 |

**ruff.** Його API не має гарантій стабільності, тому типи ruff не виходять за `syntax/`. Пробний код збирався з
вісьмома випусками без правок (№7). Дві пастки **[П]**:

- версію Python треба задати явно. Типова 3.11 позначає 37 файлів Odoo 20 як непідтримані;
- битим файл вважати лише за `errors()`. `has_syntax_errors()` рахує й непідтримуваний синтаксис, тож уся Odoo 20
  стала б «невідомою».

**Прив'язка [П].** Пакет Cargo зветься `om_struct_python`, бо двох однойменних пакетів у workspace бути не може. Його
бібліотека `_native` дає модуль `om_struct._native`, а `om_struct/__init__.py` лише переекспортує. Кореневий
`Cargo.toml` має `default-members = [".", "python"]`, інакше `cargo clippy` і `cargo test` мовчки пропускають
прив'язку, і `[workspace.lints]`, бо `[lints]` не успадковуються. `exclude` не пускає `docs/` у вихідний пакет. Таку
розкладку зібрано й установлено з вихідного пакета в чисте середовище.

**Лінти.** Макет ядра й прив'язки проходить `clippy -D warnings` з нашими налаштуваннями без жодного винятку; `unsafe`
немає в жодному крейті. **[П]**

## 10. Розглянуті альтернативи

| Варіант | Чому ні |
|---|---|
| Окремий реєстр на кожен запит, без знімка | найменше коду, але «який модуль додати в `depends`» потребує всіх модулів одразу; поділ коштує лише фільтра за набором модулів |
| salsa або інший інкрементальний рушій | складання після правки ~30 мс. Повернутися, якщо перевищить 100 мс |
| Дисковий кеш фактів | зберіг би ~0,3 с, але додав би правила застарівання. API це не змінить, тож можна додати згодом |
| Імпортувати Odoo й читати готові класи | потрібні всі її пакети Python, код модулів виконується, битий файл зупиняє все, крейта не вийде. Годиться як оракул |
| Взяти код `odoo-ls` або `odoo-lint` | перший під LGPL і на порядок більший; другий не зберігає порядку й аргументів (№9) |

### Що свідомо не робимо

Перевірка плану для кожного елемента питала, хто ним користується. Ці споживача не мають, а додати їх пізніше можна
без ламання API:

| Елемент | Коли повернутися |
|---|---|
| Незбережені буфери редактора | з'явиться споживач-редактор |
| Читати лише один модуль з залежностями (`only`) | 1,1 с виявиться забагато; тоді пошук серед усіх модулів буде неповний |
| Довільний набір модулів, набір з `auto_install` | хтось захоче структуру конкретної бази |
| Зворотний пошук «хто використовує поле» | з'явиться споживач; mypy і лінтер питають у прямому напрямку |
| Розкриття `*args, **kwargs`, злиті `_order` та інші атрибути | правила лінтера роблять це самі |
| Потоки | завантаження в mypy виявиться помітним (замір на етапі 2) |
| Робота без сорців Odoo, збережений індекс | `odoo_linter` хоче індексу для машин без сорців; вирішувати, коли він почне користуватися бібліотекою |

## 11. Ризики й непевність

1. **OCA й enterprise.** Числа з community. Enterprise недоступна. З OCA перевірено всі репозиторії гілки 19.0: з 1729
   поглядів 1705 збіглися з Odoo повністю, решта 24 пояснено й покрито двома `Gap` (№11) **[П]**. З гілки 18.0
   перевірено лише `web`, гілок 17.0 і 20.0 не перевіряли.
2. **Прототип не є ядром.** Збіги отримано кодом на Python; ядро мусить відтворити їх з нуля. Саме тому оракул стоїть
   у кожному кроці.
3. **Битий `__init__.py`:** правило є, ширину його дії не міряли.
4. **Холодний диск, Windows, macOS, проміжні версії saas** не перевіряли; saas-версії відхиляються.
5. **Оновлення ruff** може вимагати правок у `syntax/`.
6. **Пам'ять плагіна:** порядок класу рахується в погляді його модуля, тож для `sale` потрібні 23 погляди, за оцінкою
   близько 0,5 МБ кожен. Заміряти на етапі 2.

## 12. Рішення користувача

| Питання | Рішення (2026-12-26) |
|---|---|
| Межі | лише структура Python; без XML і JavaScript |
| Після ядра | пакет для Python |
| Назва | `om_struct` |
| Публікація | поки ні |
| Версії Odoo | 17-20 |
| Вивід оракула в репозиторії | не зберігаємо, генеруємо з локальних сорців |
| Enterprise / OCA | немає / для перевірки беруться всі репозиторії OCA гілки 19.0 |
