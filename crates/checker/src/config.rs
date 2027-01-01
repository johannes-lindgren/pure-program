//! Which rules run on which files, from `check` in `pure-program.config.ts`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use pure_analysis::{EffectNames, relative};
use pure_correctness::{Errors, NAMES, OFF_BY_DEFAULT};
use serde_json::{Map, Value};

use crate::glob::Matcher;
use crate::options::OPTIONS;
use crate::rule::Rule;
use crate::rules::allowed_effects::AllowedEffects;
use crate::rules::correctness::{CORRECTNESS, Correctness};
use crate::rules::forbidden_effects::ForbiddenEffects;
use crate::rules::pure_modules::PureModules;
use crate::rules::require_pure::RequirePure;

/// The names that the settings give to effects.
pub type Names = EffectNames;

/// What rules need to read their options.
pub struct Given<'g> {
    pub names: &'g Names,
    /// The one of the config, where paths in it start.
    pub folder: &'g str,
}

/// Makes a rule with the options from a config. `None` stands for `true`.
type Create = fn(Option<&Value>, &Given) -> Result<Rc<dyn Rule>, String>;

struct KnownRule {
    name: &'static str,
    /// Whether it runs if the config does not name it.
    is_on: bool,
    create: Create,
}

/// To add a rule, write it in `rules/`, and add it here. The errors of `correctness` are not in this list.
const RULES: [KnownRule; 4] = [
    KnownRule {
        name: "allowed-effects",
        is_on: true,
        create: |options, given| {
            Ok(match options {
                Some(options) => Rc::new(AllowedEffects::read(options, given.names)?),
                None => Rc::new(AllowedEffects::default()),
            })
        },
    },
    KnownRule {
        name: "forbidden-effects",
        is_on: true,
        create: |options, _| {
            Ok(match options {
                Some(options) => Rc::new(ForbiddenEffects::read(options)?),
                None => Rc::new(ForbiddenEffects::default()),
            })
        },
    },
    KnownRule {
        name: "pure-modules",
        // The module that starts an app has to do something.
        is_on: false,
        create: |options, given| {
            Ok(match options {
                Some(options) => Rc::new(PureModules::read(options, given)?),
                None => Rc::new(PureModules::default()),
            })
        },
    },
    KnownRule {
        name: "require-pure",
        is_on: true,
        create: |options, _| without_options(options, Rc::new(RequirePure)),
    },
];

fn without_options(options: Option<&Value>, rule: Rc<dyn Rule>) -> Result<Rc<dyn Rule>, String> {
    match options {
        Some(_) => Err("it must be true or false".to_owned()),
        None => Ok(rule),
    }
}

/// The names in the config and in comments.
pub fn error_names() -> impl Iterator<Item = &'static str> {
    let names = RULES.iter().map(|rule| rule.name);
    names.chain(NAMES.iter().copied())
}

/// By the index of the rule. `None` for one that is turned off.
type Chosen = HashMap<usize, Option<Rc<dyn Rule>>>;

struct Entry {
    wanted: Matcher,
    ignored: Matcher,
    rules: Chosen,
    /// Which errors of `correctness` are on or off.
    errors: HashMap<&'static str, bool>,
    /// Whether projects need the options of TypeScript.
    needs_options: Option<bool>,
}

impl Entry {
    /// The path is from the folder of the config.
    fn is_about(&self, path: &str) -> bool {
        self.wanted.is_match(path) && !self.ignored.is_match(path)
    }
}

fn patterns_in(value: Option<&Value>, place: &str) -> Result<Option<Vec<String>>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    let patterns = value
        .as_array()
        .map_or(std::slice::from_ref(value), Vec::as_slice);
    let texts = patterns.iter().map(|each| each.as_str().map(str::to_owned));
    texts
        .collect::<Option<_>>()
        .map(Some)
        .ok_or_else(|| format!("{place} must be a pattern or a list of them"))
}

fn read_rule(
    index: usize,
    options: &Value,
    given: &Given,
) -> Result<(usize, Option<Rc<dyn Rule>>), String> {
    let options = match options {
        Value::Bool(false) => return Ok((index, None)),
        Value::Bool(true) => None,
        options => Some(options),
    };
    let rule = (RULES[index].create)(options, given);
    Ok((index, Some(rule?)))
}

fn is_on_by_default(error: &str) -> bool {
    !OFF_BY_DEFAULT.contains(&error)
}

fn read_switch(rules: &Map<String, Value>, name: &str) -> Result<Option<bool>, String> {
    let value = rules.get(name).map(|value| {
        let value = value.as_bool();
        value.ok_or_else(|| format!(", \"{name}\": it must be true or false"))
    });
    value.transpose()
}

/// `correctness` stands for all of its errors, apart from those that are off by default, and the name of one counts more than that.
fn read_errors(rules: &Map<String, Value>) -> Result<HashMap<&'static str, bool>, String> {
    let is_on = |name| read_switch(rules, name);
    let all = is_on(CORRECTNESS)?;
    let mut errors = HashMap::new();
    for &name in NAMES {
        if let Some(is_on) = is_on(name)?.or_else(|| all.map(|all| all && is_on_by_default(name))) {
            errors.insert(name, is_on);
        }
    }
    Ok(errors)
}

/// The rules in an entry, and which errors of `correctness` it turns on or off.
fn read_rules(
    rules: &Map<String, Value>,
    given: &Given,
) -> Result<(Chosen, HashMap<&'static str, bool>), String> {
    let mut chosen = Chosen::new();
    for (name, options) in rules {
        if let Some(index) = RULES.iter().position(|rule| rule.name == name) {
            let (index, rule) = read_rule(index, options, given)
                .map_err(|mistake| format!(", \"{name}\": {mistake}"))?;
            chosen.insert(index, rule);
        } else if ![CORRECTNESS, OPTIONS].contains(&name.as_str())
            && !NAMES.contains(&name.as_str())
        {
            let known: Vec<_> = error_names().chain([CORRECTNESS, OPTIONS]).collect();
            let known = known.join(", ");
            return Err(format!(
                ": there is no rule \"{name}\". These exist: {known}"
            ));
        }
    }
    Ok((chosen, read_errors(rules)?))
}

fn read_entry(entry: &Value, place: &str, given: &Given) -> Result<Entry, String> {
    let parts = entry
        .as_object()
        .and_then(|entry| Some((entry, entry.get("rules")?.as_object()?)));
    let (entry, rules): (&Map<_, _>, &Map<_, _>) =
        parts.ok_or_else(|| format!("{place} must have `rules`"))?;
    let known = ["files", "ignores", "rules"];
    if let Some(other) = entry.keys().find(|key| !known.contains(&key.as_str())) {
        return Err(format!("{place} has no option \"{other}\""));
    }
    let in_place = |error| format!("{place}{error}");
    let needs_options = read_switch(rules, OPTIONS).map_err(in_place)?;
    let (rules, errors) = read_rules(rules, given).map_err(in_place)?;
    let matcher = |name: &str, default: &[&str]| {
        let place = format!("{place}.{name}");
        let patterns = patterns_in(entry.get(name), &place)?;
        let default = || default.iter().map(|&pattern| pattern.to_owned()).collect();
        Matcher::new(&patterns.unwrap_or_else(default)).map_err(|error| format!("{place}: {error}"))
    };
    Ok(Entry {
        wanted: matcher("files", &["**"])?,
        ignored: matcher("ignores", &[])?,
        rules,
        errors,
        needs_options,
    })
}

type Active = Rc<[Rc<dyn Rule>]>;

/// Gives the rules for a file.
pub struct Selector {
    entries: Vec<Entry>,
    folder: String,
    defaults: Chosen,
    /// Most files have the same rules.
    known: RefCell<HashMap<Vec<bool>, Active>>,
}

impl Selector {
    /// Patterns are from `folder`.
    pub fn new(check: Option<&Value>, folder: &str, names: &Names) -> Result<Self, String> {
        let given = Given { names, folder };
        let entries = check.map_or(Some(&[][..]), |check| check.as_array().map(Vec::as_slice));
        let entries = entries.ok_or(
            "The config: check must be a list, such as [{ rules: { \"pure-modules\": true } }]",
        )?;
        let entries = entries.iter().enumerate().map(|(index, entry)| {
            read_entry(entry, &format!("The config: check[{index}]"), &given)
        });
        let defaults = RULES.iter().enumerate().filter(|(_, rule)| rule.is_on);
        let defaults = defaults.filter_map(|(index, rule)| {
            let rule = (rule.create)(None, &given).ok()?;
            Some((index, Some(rule)))
        });
        Ok(Self {
            entries: entries.collect::<Result<_, _>>()?,
            folder: folder.to_owned(),
            defaults: defaults.collect(),
            known: RefCell::default(),
        })
    }

    /// Whether the project of a `tsconfig.json` needs the options of TypeScript.
    pub fn needs_options(&self, config_file: &str) -> bool {
        let path = relative(&self.folder, config_file);
        let mut entries = self.entries.iter().rev();
        let own = entries.find_map(|entry| entry.needs_options.filter(|_| entry.is_about(&path)));
        own.unwrap_or(true)
    }

    /// The last entry that is about a file and names a rule counts.
    pub fn rules_for(&self, file_name: &str) -> Active {
        let path = relative(&self.folder, file_name);
        let about: Vec<_> = self
            .entries
            .iter()
            .map(|entry| entry.is_about(&path))
            .collect();
        if let Some(known) = self.known.borrow().get(&about) {
            return known.clone();
        }
        let entries = self
            .entries
            .iter()
            .zip(&about)
            .filter(|(_, is_about)| **is_about);
        let entries: Vec<_> = entries.map(|(entry, _)| entry).rev().collect();
        let mut rules: Vec<Rc<dyn Rule>> = (0..RULES.len())
            .filter_map(|index| {
                let own = entries.iter().find_map(|entry| entry.rules.get(&index));
                own.or_else(|| self.defaults.get(&index))?.clone()
            })
            .collect();
        let is_on = |name: &str| {
            let own = entries.iter().find_map(|entry| entry.errors.get(name));
            own.copied().unwrap_or_else(|| is_on_by_default(name))
        };
        let errors: Errors = NAMES.iter().copied().filter(|name| is_on(name)).collect();
        if !errors.is_empty() {
            rules.push(Rc::new(Correctness { errors }));
        }
        let rules: Active = rules.into();
        self.known.borrow_mut().insert(about, rules.clone());
        rules
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use indexmap::IndexSet;

    use super::{Names, Selector};

    fn select(check: Option<&Value>) -> Result<Selector, String> {
        let names = Names::from(IndexSet::from(["react:hook".to_owned()]));
        Selector::new(check, "/app", &names)
    }

    fn has(check: &Value, path: &str, name: &str) -> bool {
        let selector = select(Some(check)).unwrap();
        let rules = selector.rules_for(&format!("/app/{path}"));
        rules.iter().any(|rule| rule.name() == name)
    }

    #[test]
    fn runs_all_rules_but_the_one_that_an_entry_file_cannot_follow() {
        let rules = select(None).unwrap().rules_for("/app/a.ts");
        let names: Vec<_> = rules.iter().map(|rule| rule.name()).collect();
        assert!(names.contains(&"allowed-effects") && names.contains(&"require-pure"));
        assert!(!names.contains(&"pure-modules"));
        let check = json!([{ "rules": { "pure-modules": true } }]);
        assert!(has(&check, "a.ts", "pure-modules"));
    }

    #[test]
    fn the_last_entry_about_a_file_and_a_rule_counts() {
        let check = json!([
            { "rules": { "require-pure": false } },
            { "files": "src/**", "rules": { "require-pure": true } },
            { "files": ["src/old", "*.gen.ts"], "rules": { "require-pure": false, "pure-modules": true } },
        ]);
        assert!(!has(&check, "a.ts", "require-pure"));
        assert!(has(&check, "src/a.ts", "require-pure"));
        assert!(!has(&check, "src/old/a.ts", "require-pure"));
        assert!(has(&check, "src/old/a.ts", "allowed-effects"));
    }

    #[test]
    fn some_errors_are_only_on_by_name() {
        let is_on = |rules: Value| {
            let check = json!([{ "rules": rules }]);
            let rules = select(Some(&check)).unwrap().rules_for("/app/a.ts");
            let name = "strict-boolean-expressions";
            rules.iter().any(|rule| rule.errors().contains(&name))
        };
        assert!(!is_on(json!({})));
        assert!(!is_on(json!({ "correctness": true })));
        assert!(is_on(json!({ "strict-boolean-expressions": true })));
        assert!(is_on(
            json!({ "correctness": false, "strict-boolean-expressions": true })
        ));
    }

    #[test]
    fn ignored_files_are_the_opposite_of_wanted_ones() {
        for (pattern, path, is_match) in [
            ("src", "src/a.ts", true),
            ("src", "a/src/a.ts", false),
            ("**/*.{ts,tsx}", "a/b.tsx", true),
            ("src/[id].ts", "src/i.ts", false),
        ] {
            let wanted = json!([{ "files": pattern, "rules": { "pure-modules": true } }]);
            let ignored = json!([{ "ignores": pattern, "rules": { "pure-modules": true } }]);
            assert_eq!(has(&wanted, path, "pure-modules"), is_match, "{pattern}");
            assert_eq!(has(&ignored, path, "pure-modules"), !is_match, "{pattern}");
        }
    }

    #[test]
    fn mistakes_are_errors() {
        let allowed = |options: Value| json!([{ "rules": { "allowed-effects": options } }]);
        let modules = |options: Value| json!([{ "rules": { "pure-modules": options } }]);
        for (check, message) in [
            (json!({}), "check must be a list"),
            (json!([{}]), "check[0] must have `rules`"),
            (
                json!([{ "rules": { "pure-module": true } }]),
                "check[0]: there is no rule \"pure-module\". These exist: allowed-effects",
            ),
            (
                json!([{ "rules": {} }, { "file": "src", "rules": {} }]),
                "check[1] has no option \"file\"",
            ),
            (
                json!([{ "files": [1], "rules": {} }]),
                "check[0].files must be a pattern",
            ),
            (
                json!([{ "rules": { "require-pure": "error" } }]),
                "\"require-pure\": it must be true or false",
            ),
            (
                modules(json!([])),
                "\"pure-modules\": it must be true, false, or an object",
            ),
            (
                modules(json!({ "imports": [] })),
                "it has no option \"imports\"",
            ),
            (
                modules(json!({ "allow": { "vue": [] } })),
                "`allow` must be a list",
            ),
            (
                modules(json!({ "allow": [{ "path": "vue" }] })),
                "`allow` for \"vue\" must have `effects`",
            ),
            (
                modules(
                    json!({ "scripts": [{ "path": "a.ts", "effects": [{ "kind": "mutates", "target": { "kind": "param", "index": 0 } }] }] }),
                ),
                "`effects` can only have names",
            ),
            (
                modules(json!({ "scripts": [{ "path": "a.ts", "effects": ["react:hok"] }] })),
                "`scripts` for \"a.ts\": it allows the effect \"react:hok\"",
            ),
            (
                modules(json!({ "scripts": [{ "file": "a.ts" }] })),
                "an entry of `scripts` has no option \"file\"",
            ),
            (allowed(json!({})), "\"allowed-effects\": it needs a list"),
            (
                allowed(json!([{ "functions": "f", "allow": [] }])),
                "`functions` must be a regular expression",
            ),
            (allowed(json!([{}])), "`allow` must be a list"),
            (
                allowed(json!([{ "allow": ["react:hok"] }])),
                "it allows the effect \"react:hok\", but nothing in the settings has it",
            ),
            (
                allowed(json!([{ "allow": [{ "kind": "mutates", "target": -1 }] }])),
                "`allow` has {\"kind\":\"mutates\",\"target\":-1}",
            ),
            (
                allowed(json!([{ "wrappers": "memo", "allow": [] }])),
                "`wrappers` must be a list of names",
            ),
        ] {
            let mistake = select(Some(&check)).err().unwrap_or_default();
            assert!(mistake.contains(message), "{check}: {mistake}");
        }
    }
}
