// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Compares the library with the structure that the real Odoo builds.
//!
//! See `tests/oracle/README.en.md` for how to prepare the data and run these tests.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Debug;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use om_struct::{
    Binding, FieldRef, Gap, LinkCommand, Lookup, MemberContent, ModelKind, ModelName, ModelRef,
    ModuleRef, ParameterKind, Problem, Project, RecordAction, RecordDefinitionRef, RecordValue,
    Signature, Snapshot, Unavailability, Value, View,
};

const ALL: &str = "*";

/// What every comparison looks at, at least: nine tenths of what it compared when this was written.
/// So a change of the library that makes it skip a large part cannot pass.
const AT_LEAST: [(&str, [usize; 5]); 8] = [
    //             17.0     18.0     19.0     20.0      OCA
    ("arguments", [260_000, 287_000, 305_000, 332_000, 679_000]),
    ("classes", [12_600, 14_000, 14_500, 15_700, 36_500]),
    ("models", [436_000, 500_000, 528_000, 544_000, 1_269_000]),
    ("members", [33_000, 38_000, 38_000, 42_000, 78_000]),
    ("targets", [9_300, 11_600, 12_700, 13_800, 0]),
    ("locations", [42_000, 48_000, 48_000, 53_000, 0]),
    ("extents", [73_000, 83_000, 89_000, 98_000, 190_000]),
    ("records", [20_700, 22_400, 22_400, 15_900, 48_100]),
];
const DUMPS: [&str; 5] = ["17.0", "18.0", "19.0", "20.0", "oca-19.0"];

/// Parameters that only running the code gives are not compared: at most this many per dump.
const COMPUTED_AT_MOST: [usize; 5] = [275, 305, 285, 1500, 710];

/// Computed names of parents leave some models of OCA with gaps; in Odoo itself none has any.
const MODELS_WITH_GAPS_IN_OCA: usize = 6500;

/// The data written by `dump.py` and the snapshot of the same sources.
struct Case {
    dump: PathBuf,
    snapshot: Snapshot,
}

impl Case {
    fn is_oca(&self) -> bool {
        self.dump.ends_with("oca-19.0")
    }

    /// Which number of `AT_LEAST` and `COMPUTED_AT_MOST` belongs to this dump.
    fn column(&self) -> usize {
        let dump = self.dump.file_name().and_then(|name| name.to_str());
        DUMPS.iter().position(|&name| Some(name) == dump).unwrap()
    }
}

/// Collects differences so that one run shows all of them.
#[derive(Default)]
struct Differences {
    checked: usize,
    found: Vec<String>,
}

impl Differences {
    fn check<T: PartialEq + Debug>(&mut self, what: impl FnOnce() -> String, ours: &T, odoo: &T) {
        self.checked += 1;
        if ours != odoo {
            self.found
                .push(format!("{}\n    ours {ours:?}\n    odoo {odoo:?}", what()));
        }
    }

    /// `OM_STRUCT_SHOW=1000` prints more than the first differences.
    fn shown() -> usize {
        let wanted = std::env::var("OM_STRUCT_SHOW").ok();
        wanted.and_then(|text| text.parse().ok()).unwrap_or(15)
    }

    /// Fails unless as much was compared as `AT_LEAST` says for this dump.
    fn finish_all(self, what: &str, case: &Case) {
        let (_, at_least) = AT_LEAST.iter().find(|(name, _)| *name == what).unwrap();
        let (checked, at_least) = (self.checked, at_least[case.column()]);
        self.finish(what);
        assert!(
            checked >= at_least,
            "{what}: {checked} compared, not {at_least}"
        );
    }

    fn finish(self, what: &str) {
        println!(
            "{what}: {} checked, {} differ",
            self.checked,
            self.found.len()
        );
        assert!(self.checked > 0, "nothing was compared");
        let shown: Vec<_> = self
            .found
            .iter()
            .take(Self::shown())
            .map(String::as_str)
            .collect();
        assert!(
            self.found.is_empty(),
            "{} differences:\n{}",
            self.found.len(),
            shown.join("\n")
        );
    }
}

impl Case {
    fn new(version: &str) -> Self {
        let sources = std::env::var("OM_STRUCT_ODOO_SOURCES")
            .expect("OM_STRUCT_ODOO_SOURCES must name the directory with 17.0 … 20.0");
        let odoo = PathBuf::from(sources).join(version);
        Self::open(version, &odoo, &[])
    }

    fn open(dump: &str, odoo: &PathBuf, addons: &[PathBuf]) -> Self {
        let dump = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/oracle")
            .join(dump);
        Self {
            dump,
            snapshot: Project::open(odoo, addons).unwrap().snapshot(),
        }
    }

    fn lines(&self, file: &str) -> Vec<Vec<String>> {
        let text =
            fs::read_to_string(self.dump.join(file)).expect("run tests/oracle/dump.py first");
        text.lines()
            .map(|line| line.split('\t').map(str::to_owned).collect())
            .collect()
    }

    fn view(&self, name: &str) -> View {
        if name == ALL {
            self.snapshot.view_all()
        } else {
            self.snapshot.view(name).unwrap()
        }
    }
}

/// Runs the check on every line, the lines being shared between threads.
fn in_parallel<T: Sync>(items: &[T], check: impl Fn(&T, &mut Differences) + Sync) -> Differences {
    let threads = std::thread::available_parallelism()
        .map_or(4, usize::from)
        .min(8);
    let mut total = Differences::default();
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|worker| {
                let check = &check;
                scope.spawn(move || {
                    let mut differences = Differences::default();
                    let own = items.iter().skip(worker).step_by(threads);
                    own.for_each(|item| check(item, &mut differences));
                    differences
                })
            })
            .collect();
        for worker in workers {
            let part = worker.join().unwrap();
            total.checked += part.checked;
            total.found.extend(part.found);
        }
    });
    total
}

fn modules_match(case: &Case) {
    let odoo: Vec<_> = case.lines("modules.txt").into_iter().flatten().collect();
    let loaded = case
        .snapshot
        .modules()
        .filter(|module| module.unavailability().is_none());
    let ours: Vec<_> = loaded.map(|module| module.name().to_owned()).collect();
    let mut differences = Differences::default();
    differences.check(|| "order of modules".into(), &ours, &odoo);
    let failed = case.lines("failed.txt");
    assert!(failed.is_empty(), "Odoo could not import: {failed:?}");
    println!("{} modules", ours.len());
    assert!(ours.len() > 500, "only {} modules", ours.len());
    differences.finish("modules");
}

/// Name, then type of a field or binding and signature of a method.
type Members = BTreeMap<String, String>;

struct OdooClass {
    module: String,
    name: String,
    model: String,
    fields: Members,
    methods: Members,
}

fn odoo_classes(case: &Case) -> (Vec<OdooClass>, Vec<String>) {
    let mut classes: Vec<OdooClass> = Vec::new();
    let mut base = Vec::new();
    for line in case.lines("classes.tsv") {
        let line: Vec<_> = line.iter().map(String::as_str).collect();
        match line[..] {
            ["C", module, name, model] => classes.push(OdooClass {
                module: module.into(),
                name: name.into(),
                model: model.into(),
                fields: Members::new(),
                methods: Members::new(),
            }),
            ["F", name, kind] => {
                classes
                    .last_mut()
                    .unwrap()
                    .fields
                    .insert(name.into(), kind.into());
            }
            ["M", name, binding, signature] => {
                let methods = &mut classes.last_mut().unwrap().methods;
                methods.insert(name.into(), format!("{binding} {signature}"));
            }
            ["B", ref names @ ..] => base = names.iter().map(|&name| name.to_owned()).collect(),
            _ => panic!("unexpected line {line:?}"),
        }
    }
    (classes, base)
}

fn signature_text(signature: &Signature) -> String {
    let parameters = signature.parameters().iter().map(|parameter| {
        let mark = match parameter.kind {
            ParameterKind::PositionalOnly => "/",
            ParameterKind::PositionalOrKeyword => "",
            ParameterKind::VarPositional => "*",
            ParameterKind::KeywordOnly => "k",
            ParameterKind::VarKeyword => "**",
        };
        let default = match &parameter.default {
            None => String::new(),
            Some(value @ (Value::None | Value::Bool(_) | Value::Int(_))) => format!("={value}"),
            Some(_) => "=".into(),
        };
        format!("{mark}{}{default}", parameter.name)
    });
    parameters.collect::<Vec<_>>().join(",")
}

/// A class in a loop is created many times, but it is written once.
fn without_repeated_loops(classes: &[OdooClass]) -> impl Iterator<Item = &OdooClass> {
    let mut previous = "";
    classes.iter().filter(move |class| {
        let is_repeated = class.name == previous && class.name.ends_with(".NewModel");
        previous = &class.name;
        !is_repeated
    })
}

/// Hides the values of defaults that are written as names of constants.
fn without_computed_defaults(odoo: &str, ours: &str) -> String {
    let computed: BTreeSet<_> = ours
        .split([',', ' '])
        .filter(|part| part.ends_with('='))
        .collect();
    let part = |part: &str| {
        let name = part.split_inclusive('=').next().unwrap_or(part).to_owned();
        if computed.contains(&*name) {
            name
        } else {
            part.to_owned()
        }
    };
    let (binding, parameters) = odoo.split_once(' ').unwrap();
    let parameters: Vec<_> = parameters.split(',').map(part).collect();
    format!("{binding} {}", parameters.join(","))
}

fn classes_match(case: &Case) {
    let mut differences = Differences::default();
    let (classes, _) = odoo_classes(case);
    let mut by_module: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for class in &classes {
        by_module
            .entry(&class.module)
            .or_default()
            .push(&class.name);
    }
    by_module.values_mut().for_each(Vec::dedup);
    for (module, names) in by_module {
        let ours = case.snapshot.module(module).unwrap();
        let mut ours: Vec<_> = ours
            .definitions()
            .map(|class| class.qualified_name())
            .collect();
        ours.dedup();
        differences.check(|| format!("classes of {module}"), &ours, &names);
    }
    let modules: Vec<_> = case.snapshot.modules().collect();
    let ours: Vec<_> = modules
        .iter()
        .filter(|module| module.unavailability().is_none())
        .flat_map(ModuleRef::definitions)
        .collect();
    let gaps = case.snapshot.view_all().gaps();
    let changed_by_code: BTreeSet<&str> = gaps
        .iter()
        .filter_map(|gap| match gap {
            Gap::RuntimeMembers { class } => Some(&**class),
            _ => None,
        })
        .collect();
    let mut wrapped = 0;
    let theirs: Vec<_> = without_repeated_loops(&classes).collect();
    differences.check(|| "number of classes".into(), &ours.len(), &theirs.len());
    for (ours, class) in ours.into_iter().zip(theirs) {
        differences.check(
            || "name of a class".into(),
            &ours.qualified_name(),
            &&*class.name,
        );
        let ModelName::Literal(name) = ours.model() else {
            continue;
        };
        differences.check(
            || format!("model of {}", class.name),
            &&**name,
            &&*class.model,
        );
        let mut fields = Members::new();
        let mut methods = Members::new();
        for member in ours.members() {
            match member.content() {
                MemberContent::Field(field) => {
                    fields.insert(member.name().into(), field.kind().into());
                }
                MemberContent::Method(method) => {
                    let binding = match method.binding() {
                        Binding::Instance => "instance",
                        Binding::Class => "classmethod",
                        Binding::Static => "staticmethod",
                        Binding::Property => "property",
                    };
                    let signature = signature_text(method.signature());
                    methods.insert(member.name().into(), format!("{binding} {signature}"));
                }
                MemberContent::Attribute => {}
            }
        }
        let mut odoo_methods = class.methods.clone();
        for (name, text) in &mut odoo_methods {
            let Some(ours) = methods.get(name) else {
                continue;
            };
            if text.ends_with(" ?") {
                wrapped += 1;
                text.clone_from(ours);
            }
            *text = without_computed_defaults(text, ours);
        }
        if fields != class.fields && changed_by_code.contains(&*class.name) {
            println!("fields of {} are added at run time", class.name);
        } else {
            differences.check(
                || format!("fields of {}", class.name),
                &fields,
                &class.fields,
            );
        }
        differences.check(
            || format!("methods of {}", class.name),
            &methods,
            &odoo_methods,
        );
    }
    println!("{wrapped} methods are hidden by a decorator, only their names are compared");
    differences.finish_all("classes", case);
}

struct OdooModel {
    name: String,
    kind: String,
    linearization: Vec<String>,
    delegated: BTreeSet<String>,
}

fn words(text: &str) -> impl Iterator<Item = String> {
    text.split(' ')
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
}

/// The models of every view: the lines of the dump turned the other way.
fn odoo_views(case: &Case) -> Vec<(String, Vec<OdooModel>)> {
    let mut views: HashMap<String, Vec<OdooModel>> = HashMap::new();
    for line in case.lines("models.tsv") {
        let [name, visible, kind, linearization, delegated] = &line[..] else {
            panic!("unexpected line {line:?}");
        };
        for view in words(visible) {
            views.entry(view).or_default().push(OdooModel {
                name: name.clone(),
                kind: kind.clone(),
                linearization: words(linearization).collect(),
                delegated: words(delegated).collect(),
            });
        }
    }
    views.into_iter().collect()
}

fn models_match(case: &Case) {
    let views = odoo_views(case);
    println!("{} views", views.len());
    let unknown = AtomicUsize::new(0);
    let incomplete = AtomicUsize::new(0);
    let differences = in_parallel(&views, |(name, models), differences| {
        let view = case.view(name);
        let ours: BTreeSet<_> = view.models().map(|model| model.name()).collect();
        let known: BTreeSet<_> = models.iter().map(|model| &*model.name).collect();
        let extra: Vec<_> = ours.difference(&known).collect();
        differences.check(
            || format!("models only in our view {name}"),
            &extra,
            &Vec::new(),
        );
        for model in models {
            match view.model(&model.name) {
                Lookup::Found(ours) if ours.gaps().is_empty() => {
                    model_matches(name, &ours, model, differences);
                }
                Lookup::Found(_) => {
                    incomplete.fetch_add(1, Ordering::Relaxed);
                }
                Lookup::Unknown(gaps) => {
                    let is_computed = gaps
                        .iter()
                        .any(|gap| matches!(gap, Gap::DynamicModel { .. }));
                    differences.check(
                        || format!("reason why {} is unknown in {name}", model.name),
                        &is_computed,
                        &true,
                    );
                    unknown.fetch_add(1, Ordering::Relaxed);
                }
                Lookup::Absent => {
                    differences.check(|| format!("{name}: {}", model.name), &"absent", &"exists");
                }
            }
        }
    });
    let incomplete = incomplete.into_inner();
    println!("{} models are unknown", unknown.into_inner());
    println!("{incomplete} models have gaps");
    let allowed = if case.is_oca() {
        MODELS_WITH_GAPS_IN_OCA
    } else {
        0
    };
    differences.finish_all("models", case);
    assert!(incomplete <= allowed, "{incomplete} models have gaps");
}

fn model_matches(view: &str, ours: &ModelRef<'_>, odoo: &OdooModel, differences: &mut Differences) {
    let kind = match ours.kind() {
        ModelKind::Regular => "regular",
        ModelKind::Abstract => "abstract",
        ModelKind::Transient => "transient",
    };
    let what = |part: &str| format!("{part} of {} in {view}", odoo.name);
    differences.check(|| what("kind"), &kind, &&*odoo.kind);
    let linearization: Vec<_> = ours
        .linearization()
        .map(|class| class.qualified_name().to_owned())
        .collect();
    differences.check(|| what("order"), &linearization, &odoo.linearization);
    let delegated: BTreeSet<_> = ours
        .fields()
        .filter_map(|field| {
            let parent = field.delegation()?;
            Some(format!(
                "{}:{}:{}",
                field.name(),
                parent.field,
                parent.model
            ))
        })
        .collect();
    differences.check(|| what("delegated fields"), &delegated, &odoo.delegated);
}

/// Everything that a model of Odoo has is found or unknown, but never absent.
fn nothing_known_is_absent(case: &Case) {
    let (classes, base) = odoo_classes(case);
    let view = case.snapshot.view_all();
    let differences = in_parallel(&classes, |class, differences| {
        let Lookup::Found(model) = view.model(&class.model) else {
            return;
        };
        let is_replaced = model
            .linearization()
            .all(|definition| definition.qualified_name() != class.name);
        if is_replaced {
            return;
        }
        for name in class.fields.keys().chain(class.methods.keys()) {
            let is_absent = matches!(model.member(name), Lookup::Absent);
            differences.check(|| format!("{}.{name}", class.model), &is_absent, &false);
        }
    });
    differences.finish_all("members", case);
    let mut differences = Differences::default();
    let partner = view.model("res.partner").found().unwrap();
    for name in base {
        let is_absent = matches!(partner.member(&name), Lookup::Absent);
        differences.check(|| format!("BaseModel.{name}"), &is_absent, &false);
    }
    differences.finish("members of BaseModel");
}

/// Odoo puts its own functions where a field follows another one or lives in a special column, and
/// Odoo 20 marks copies of names.
fn is_own_function(field: &FieldRef<'_>, argument: &str, odoo: &str) -> bool {
    let is_related = field.argument("related").is_some();
    let is_special = is_related
        || field.argument(argument).is_none()
        || field.argument("sparse").is_some()
        || field.argument("company_dependent") == Some(Value::Bool(true));
    let is_function = matches!(argument, "compute" | "inverse" | "search") && is_special;
    odoo == "?"
        && (is_function || (argument == "copy" && matches!(field.name(), "name" | "x_name")))
}

/// The final parameters of all fields when every module is installed.
fn arguments_match(case: &Case) {
    let lines = case.lines("fields.tsv");
    let view = case.snapshot.view_all();
    let computed = AtomicUsize::new(0);
    let not_set_up: BTreeSet<_> = case
        .lines("errors.txt")
        .into_iter()
        .filter_map(|line| {
            let (model, _) = line[1].strip_prefix("setup of ")?.split_once(':')?;
            Some(model.to_owned())
        })
        .collect();
    let differences = in_parallel(&lines, |line, differences| {
        let [model_name, name, _, odoo @ ..] = &line[..] else {
            panic!("unexpected line {line:?}");
        };
        // `spec_driven_model` of OCA changes where the fields of these models lead to.
        if not_set_up.contains(model_name) || case.is_oca() && model_name.starts_with("nfe.40.") {
            return;
        }
        let Lookup::Found(model) = view.model(model_name) else {
            return;
        };
        let mut gaps = model.gaps();
        gaps.retain(|gap| !matches!(gap, Gap::PatchedRegistry { .. }));
        if !gaps.is_empty() {
            return;
        }
        let Lookup::Found(field) = model.field(name) else {
            differences.check(|| format!("{model_name}.{name}"), &"no field", &"a field");
            return;
        };
        // Its choices have one key twice, and Odoo 19 keeps both only in one of the two models.
        if case.is_oca() && name == "google_maps_lang_localization" {
            return;
        }
        // Another file appends a choice to a list of `base`: a known limit, see `docs/architecture.en.md`.
        let is_changed_elsewhere = name == "view_mode"
            && model_name == "ir.actions.act_window.view"
            && case.snapshot.module("base_geoengine").is_some();
        if is_changed_elsewhere {
            return;
        }
        for fact in odoo {
            let (argument, odoo) = fact.split_once('=').unwrap();
            let ours = field.argument(argument).unwrap_or(Value::None);
            if !ours.is_literal() || (ours == Value::None && field.has_unpack()) {
                computed.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            if is_own_function(&field, argument, odoo) {
                continue;
            }
            let default = odoo.strip_suffix('~');
            if default.is_some() && ours == Value::None {
                continue;
            }
            let odoo = default.unwrap_or(odoo);
            differences.check(
                || format!("{argument} of {model_name}.{name}"),
                &&*ours.to_string(),
                &odoo,
            );
        }
    });
    let computed = computed.into_inner();
    println!("{computed} parameters are computed");
    differences.finish_all("arguments", case);
    let allowed = COMPUTED_AT_MOST[case.column()];
    assert!(computed <= allowed, "{computed} parameters are computed");
}

/// Methods that fields of Odoo itself name although nobody defines them.
const MISSING_IN_ODOO: [&str; 3] = [
    "_compute_skill_id",
    "_compute_skill_level_id",
    "_inverse_phone_number",
];

/// Methods and fields that parameters of fields name do exist.
fn targets_exist(case: &Case) {
    let view = case.snapshot.view_all();
    let mut differences = Differences::default();
    for model in view.models().filter(|model| model.gaps().is_empty()) {
        for field in model.fields().filter(|field| field.delegation().is_none()) {
            let what = |name: &str| format!("{name} of {}.{}", model.name(), field.name());
            for name in ["compute", "inverse", "search"] {
                if let Some(Value::Str(method)) = field.argument(name)
                    && !MISSING_IN_ODOO.contains(&&*method)
                {
                    let exists = matches!(model.member(&method), Lookup::Found(_));
                    differences.check(|| format!("{}: {method}", what(name)), &exists, &true);
                }
            }
            let related = field.argument("related");
            if let Some(Value::Str(_) | Value::List(_) | Value::Tuple(_)) = related {
                let exists = field.related_field().is_some();
                differences.check(|| what("related"), &exists, &true);
            }
        }
    }
    differences.finish_all("targets", case);
}

/// Every location points at the name that it stands for.
fn locations_match(case: &Case) {
    let mut files: HashMap<PathBuf, String> = HashMap::new();
    let mut differences = Differences::default();
    let modules: Vec<_> = case.snapshot.modules().collect();
    for class in modules.iter().flat_map(ModuleRef::definitions) {
        for member in class.members() {
            let location = member.location();
            let text = files
                .entry(location.path().to_owned())
                .or_insert_with(|| fs::read_to_string(location.path()).unwrap());
            let span = location.span();
            let written = &text[span.start as usize..span.end as usize];
            let line = text.lines().nth(location.line() as usize - 1).unwrap();
            let expected = if member.is_implicit() {
                class.class_name()
            } else {
                member.name()
            };
            let name = written.trim_matches(['\'', '"']);
            let is_right = !name.is_empty()
                && expected.ends_with(name)
                && line[location.column() as usize..].starts_with(written);
            differences.check(|| format!("{location} {}", member.name()), &is_right, &true);
        }
        let found = case.snapshot.definition_of(class.qualified_name());
        let is_found = found.is_some_and(|found| found.qualified_name() == class.qualified_name());
        differences.check(|| class.qualified_name().into(), &is_found, &true);
    }
    differences.finish_all("locations", case);
}

/// Every definition takes the lines that `ast` of Python gives, and its text is these lines.
fn extents_match(case: &Case) {
    let mut lines: HashMap<(PathBuf, u32), BTreeSet<(u32, u32)>> = HashMap::new();
    for line in case.lines("lines.tsv") {
        let number = |at: usize| line[at].parse().unwrap();
        let place = (PathBuf::from(&line[0]), number(1));
        lines
            .entry(place)
            .or_default()
            .insert((number(2), number(3)));
    }
    let modules: Vec<_> = case.snapshot.modules().collect();
    let classes: Vec<_> = modules.iter().flat_map(ModuleRef::definitions).collect();
    let differences = in_parallel(&classes, |class, differences| {
        let path = fs::canonicalize(class.location().path()).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let text: Vec<_> = text.lines().collect();
        let members = class.members().filter(|member| !member.is_implicit());
        let members = members.map(|member| (member.location().line(), member.extent().unwrap()));
        for (line, extent) in members.chain([(class.location().line(), class.extent())]) {
            let (start, end) = (extent.start_line(), extent.end_line());
            let known = lines.get(&(path.clone(), line));
            let is_known = known.is_some_and(|known| known.contains(&(start, end)));
            differences.check(|| format!("{extent} {known:?}"), &is_known, &true);
            let expected = text[start as usize - 1..end as usize].join("\n");
            let found = extent.text().unwrap().replace("\r\n", "\n");
            differences.check(|| format!("text of {extent}"), &found, &expected);
        }
    });
    differences.finish_all("extents", case);
}

/// Only computed names of models are not understood in Odoo itself.
fn gaps_are_only_dynamic_names(case: &Case) {
    let gaps = case.snapshot.view_all().gaps();
    let is_dynamic_import = |path: &PathBuf| path.ends_with("iot_handlers/__init__.py");
    let others = gaps.iter().filter(|gap| match gap {
        Gap::DynamicModel { .. } => false,
        Gap::UnreadableFile { path, .. } => !is_dynamic_import(path),
        _ => true,
    });
    let others: Vec<_> = others.map(ToString::to_string).collect();
    println!("{} computed names", gaps.len());
    assert!(others.is_empty(), "{others:?}");
    let problems = case.snapshot.problems().into_iter();
    let problems = problems.filter(|problem| match problem {
        Problem::UnavailableModule { reason, .. } => *reason != Unavailability::NotInstallable,
        Problem::UnreadableFile { path, .. } => !is_dynamic_import(path),
        _ => true,
    });
    assert_eq!(problems.collect::<Vec<_>>(), Vec::new());
}

/// Modules whose hooks change groups or access records in a way that is not followed, found by
/// reading all hooks.
const CHANGING_HOOKS: [&[&str]; 5] = [
    &["hr_recruitment_survey", "l10n_ch", "l10n_hu_edi", "project"],
    &[
        "l10n_ch",
        "l10n_de",
        "l10n_hu_edi",
        "l10n_in",
        "l10n_mx",
        "project",
    ],
    &[
        "l10n_ch",
        "l10n_de",
        "l10n_eg_edi_eta",
        "l10n_hu_edi",
        "l10n_in",
        "l10n_mx",
        "project",
    ],
    &[
        "l10n_ch",
        "l10n_de",
        "l10n_id",
        "l10n_in",
        "l10n_mx",
        "project",
        "stock",
        "stock_fleet",
        "website",
    ],
    &[
        "base_force_record_noupdate",
        "repair_security",
        "spec_driven_model",
        "stock_move_location",
    ],
];

/// Modules whose hooks write records with values that are known.
const FOLLOWED_HOOKS_OF_OCA: [&str; 4] = [
    "partner_multi_company",
    "portal_account_personal_data_only",
    "portal_sale_personal_data_only",
    "product_usability",
];

/// Whether an install hook writes the record.
fn is_from_hook(record: &RecordDefinitionRef<'_>) -> bool {
    let path = record.location().path();
    path.extension().is_some_and(|name| name == "py")
}

fn hooks_match(case: &Case) {
    let modules = case.snapshot.modules();
    let followed = modules.filter(|module| module.records().iter().any(is_from_hook));
    let followed: BTreeSet<_> = followed.map(|module| module.name()).collect();
    let of_oca = FOLLOWED_HOOKS_OF_OCA.iter().filter(|_| case.is_oca());
    let expected: BTreeSet<_> = of_oca.copied().chain(["product_expiry"]).collect();
    assert_eq!(followed, expected);
    let view = case.snapshot.view_all();
    let mut found = BTreeSet::new();
    for gap in view.access_gaps() {
        let path = gap
            .path()
            .filter(|path| path.extension().is_some_and(|name| name == "py"));
        if let Some(path) = path.filter(|_| gap.kind() == "RecordsChangedByCode") {
            let module = case.snapshot.module_of(path).unwrap();
            found.insert(module.name().to_owned());
        }
    }
    let mut expected: BTreeSet<_> = CHANGING_HOOKS[case.column()]
        .iter()
        .map(|&name| name.to_owned())
        .collect();
    if case.is_oca() {
        expected.extend(CHANGING_HOOKS[2].iter().map(|&name| name.to_owned()));
    }
    assert_eq!(found, expected);
}

/// What `records.py` writes for a record: its place and then its fields.
fn record_lines(record: &RecordDefinitionRef<'_>) -> Vec<String> {
    let module = record.module();
    let extent = record.extent();
    let path = extent.path().strip_prefix(module.path()).unwrap();
    let action = match record.action() {
        RecordAction::Record => "record",
        RecordAction::Write => "write",
    };
    let first = format!(
        "record\t{}\t{}\t{}\t{}\t{action}\t{}\t{}",
        module.name(),
        path.display(),
        record.model(),
        record.xmlid().unwrap(),
        extent.start_line(),
        extent.end_line()
    );
    let fields = record.fields().into_iter().map(|field| {
        assert_eq!(field.problem(), None, "{}", record.location());
        let (kind, value) = record_value(field.value());
        let value = value
            .replace('\\', "\\\\")
            .replace('\n', "\\n")
            .replace('\t', "\\t")
            .replace('\r', "\\r");
        format!("field\t{}\t{kind}\t{value}\t{}", field.name(), field.line())
    });
    std::iter::once(first).chain(fields).collect()
}

fn record_value(value: &RecordValue) -> (&'static str, String) {
    match value {
        RecordValue::Text(text) => ("text", text.to_string()),
        RecordValue::Ref(id) => ("ref", id.to_string()),
        RecordValue::Value(value) => ("value", value.to_string()),
        RecordValue::ModelSearch(model) => ("search", model.to_string()),
        RecordValue::Commands(commands) => {
            let commands = commands.iter().map(|command| match command {
                LinkCommand::Link(id) => format!("link {id}"),
                LinkCommand::Unlink(id) => format!("unlink {id}"),
                LinkCommand::Clear => "clear".into(),
                LinkCommand::Set(ids) => format!("set {}", ids.join(",")),
            });
            ("commands", commands.collect::<Vec<_>>().join(";"))
        }
        RecordValue::Computed(_) => ("computed", String::new()),
        other => panic!("unknown value {other:?}"),
    }
}

/// Records of files of data against the independent reader `records.py`.
fn records_match(case: &Case) {
    let mut expected: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut module = String::new();
    for line in case.lines("records.tsv") {
        if line[0] != "field" {
            module.clone_from(&line[1]);
        }
        let lines = expected.entry(module.clone()).or_default();
        lines.push(line.join("\t"));
    }
    let mut differences = Differences::default();
    let missing = case.snapshot.data_problems();
    for module in case.snapshot.modules() {
        let expected = expected.remove(module.name()).unwrap_or_default();
        let (absent, expected): (Vec<_>, Vec<_>) = expected
            .into_iter()
            .partition(|line| line.starts_with("missing"));
        let absent_here = missing
            .iter()
            .filter(|problem| problem.module() == Some(module.name()));
        differences.check(
            || format!("missing files of {}", module.name()),
            &absent_here.count(),
            &absent.len(),
        );
        // The reader does not know what install hooks write.
        let mut records = module.records();
        records.retain(|record| !is_from_hook(record));
        let ours: Vec<_> = records.iter().flat_map(record_lines).collect();
        differences.check(
            || format!("number of lines of {}", module.name()),
            &ours.len(),
            &expected.len(),
        );
        for (ours, expected) in ours.iter().zip(&expected) {
            differences.check(|| module.name().into(), ours, expected);
        }
    }
    let unknown: Vec<_> = expected.keys().collect();
    assert!(unknown.is_empty(), "modules without records: {unknown:?}");
    differences.finish_all("records", case);
}

macro_rules! compare_with_odoo {
    ($($module:ident $version:literal)*) => {$(
        mod $module {
            use super::*;

            #[test]
            #[ignore = "needs the sources of Odoo"]
            fn modules() {
                modules_match(&Case::new($version));
            }

            #[test]
            #[ignore = "needs the sources of Odoo"]
            fn hooks() {
                hooks_match(&Case::new($version));
            }

            #[test]
            #[ignore = "needs the sources of Odoo"]
            fn records() {
                records_match(&Case::new($version));
            }

            #[test]
            #[ignore = "needs the sources of Odoo"]
            fn classes() {
                classes_match(&Case::new($version));
            }

            #[test]
            #[ignore = "needs the sources of Odoo"]
            fn models() {
                models_match(&Case::new($version));
            }

            #[test]
            #[ignore = "needs the sources of Odoo"]
            fn members() {
                nothing_known_is_absent(&Case::new($version));
            }

            #[test]
            #[ignore = "needs the sources of Odoo"]
            fn arguments() {
                arguments_match(&Case::new($version));
            }

            #[test]
            #[ignore = "needs the sources of Odoo"]
            fn targets() {
                targets_exist(&Case::new($version));
            }

            #[test]
            #[ignore = "needs the sources of Odoo"]
            fn locations() {
                locations_match(&Case::new($version));
            }

            #[test]
            #[ignore = "needs the sources of Odoo"]
            fn extents() {
                extents_match(&Case::new($version));
            }

            #[test]
            #[ignore = "needs the sources of Odoo"]
            fn gaps() {
                gaps_are_only_dynamic_names(&Case::new($version));
            }
        }
    )*};
}

compare_with_odoo! {
    odoo_17 "17.0"
    odoo_18 "18.0"
    odoo_19 "19.0"
    odoo_20 "20.0"
}

/// The repositories of OCA for Odoo 19.0 with everything that Odoo itself has.
fn oca() -> Case {
    let directory = |name: &str| {
        let path = std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
        PathBuf::from(path)
    };
    let odoo = directory("OM_STRUCT_ODOO_SOURCES").join("19.0");
    let entries = fs::read_dir(directory("OM_STRUCT_OCA")).unwrap();
    let mut repositories: Vec<_> = entries.map(|entry| entry.unwrap().path()).collect();
    repositories.sort();
    Case::open("oca-19.0", &odoo, &repositories)
}

#[test]
#[ignore = "needs the sources of Odoo and OCA"]
fn oca_modules() {
    modules_match(&oca());
}

/// The modules of OCA in whose views a member that nobody has may still exist.
const UNKNOWN_VIEWS: [&str; 12] = [
    "cross_connect_client",
    "fs_attachment_environment",
    "fs_attachment_s3_environment",
    "fs_storage_environment",
    "l10n_br_account_nfe",
    "l10n_br_nfe",
    "l10n_br_nfse_nacional",
    "mail_environment",
    "server_environment",
    "server_environment_ir_config_parameter",
    "spec_driven_model",
    "webservice_server_env",
];

/// Lists why answers are unknown and checks that whole views are rarely affected.
#[test]
#[ignore = "needs the sources of Odoo and OCA"]
fn oca_gaps() {
    let case = oca();
    let mut reasons: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut unknown_views = Vec::new();
    let modules = case.snapshot.modules();
    for module in modules.filter(|module| module.unavailability().is_none()) {
        let view = case.view(module.name());
        for gap in view.gaps() {
            let modules = reasons.entry(gap.to_string()).or_default();
            modules.insert(module.name().to_owned());
        }
        let partner = view.model("res.partner").found().unwrap();
        if matches!(partner.member("no such member"), Lookup::Unknown(_)) {
            unknown_views.push(module.name().to_owned());
        }
    }
    for (reason, modules) in &reasons {
        let example = modules.iter().next().unwrap();
        println!("{:4} views, for example {example}: {reason}", modules.len());
    }
    println!("views without certain answers: {unknown_views:?}");
    unknown_views.retain(|module| !UNKNOWN_VIEWS.contains(&module.as_str()));
    assert!(unknown_views.is_empty(), "more views: {unknown_views:?}");
}

#[test]
#[ignore = "needs the sources of Odoo and OCA"]
fn oca_classes() {
    classes_match(&oca());
}

#[test]
#[ignore = "needs the sources of Odoo and OCA"]
fn oca_models() {
    models_match(&oca());
}

#[test]
#[ignore = "needs the sources of Odoo and OCA"]
fn oca_arguments() {
    arguments_match(&oca());
}

#[test]
#[ignore = "needs the sources of Odoo and OCA"]
fn oca_extents() {
    extents_match(&oca());
}

#[test]
#[ignore = "needs the sources of Odoo and OCA"]
fn oca_records() {
    records_match(&oca());
}

#[test]
#[ignore = "needs the sources of Odoo and OCA"]
fn oca_members() {
    nothing_known_is_absent(&oca());
}

#[test]
#[ignore = "needs the sources of Odoo and OCA"]
fn oca_hooks() {
    hooks_match(&oca());
}
