//! The list of a tag such as `@effects network, throws, mutates(items)`: the most that a function may do.

use std::borrow::Cow;
use std::rc::Rc;

use regex::Regex;
use std::sync::LazyLock;

use indexmap::IndexSet;
use pure_core::{Effect, Outside};

use crate::effects::{EFFECTS, Place, effect_name, effect_named, is_allowed};
use crate::spelling::distance;

/// What goes before a list is resolved: a place can still be the name of a parameter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WrittenList {
    /// As it is in the code.
    pub text: String,
    pub names: Vec<String>,
    pub mutates: Vec<String>,
    pub escapes: Vec<String>,
    /// What is wrong with it, as a sentence. A list with a mistake still counts, but it allows less.
    pub mistake: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectList {
    /// For a message.
    pub text: String,
    pub names: Vec<String>,
    pub mutates: Vec<Place>,
    pub escapes: Vec<Place>,
    /// What may be changed that is not an argument.
    pub outside: Vec<Outside>,
    /// How many parameters there are where the list is written.
    pub count: usize,
    pub mistake: Option<String>,
}

static ABOUT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(mutates|escapes)\s*\(\s*([^\s,()]+)\s*\)$").expect("it is valid")
});
static ABOUT_START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(mutates|escapes)(?-u:\b)").expect("it is valid"));

/// Splits at commas that are not inside of parentheses.
fn split(text: &str) -> Vec<&str> {
    let mut parts = vec![];
    let mut start = 0;
    for (index, _) in text.match_indices(',') {
        let rest = &text[index + 1..];
        let is_inside = rest
            .find(['(', ')'])
            .is_some_and(|next| rest[next..].starts_with(')'));
        if !is_inside {
            parts.push(&text[start..index]);
            start = index + 1;
        }
    }
    parts.push(&text[start..]);
    parts
}

/// Reads what goes after `@effects`.
pub fn parse_list(text: &str) -> WrittenList {
    let mut list = WrittenList {
        text: text.to_owned(),
        ..WrittenList::default()
    };
    if text.is_empty() {
        list.mistake = Some("`@effects` needs at least one effect, as in `@effects network, throws`. For a function without any, use `@pure`.".to_owned());
        return list;
    }
    for item in split(text).into_iter().map(str::trim) {
        let mistake = if let Some(found) = ABOUT.captures(item) {
            let places = if &found[1] == "mutates" {
                &mut list.mutates
            } else {
                &mut list.escapes
            };
            places.push(found[2].to_owned());
            continue;
        } else if let Some(about) = ABOUT_START
            .find(item)
            .filter(|about| !item[about.end()..].starts_with(':'))
        {
            let about = about.as_str();
            format!(
                "`{item}` has to name one parameter, as in `{about}(items)`. It can also be a position such as `0`, or `this`."
            )
        } else if item.is_empty() {
            "There is a comma too many in `@effects`.".to_owned()
        } else if let Some(start) = item.find('@') {
            let is_part =
                |letter: char| letter.is_ascii_alphanumeric() || letter == '_' || letter == '-';
            let rest = &item[start + 1..];
            let end = rest.find(|letter| !is_part(letter)).unwrap_or(rest.len());
            format!(
                "`@{}` has to go before `@effects`, or on a line of its own.",
                &rest[..end]
            )
        } else if !item.contains(|letter: char| letter.is_whitespace() || "()".contains(letter)) {
            list.names.push(item.to_owned());
            continue;
        } else {
            format!(
                "`{item}` is not an effect. Put a comma between two effects, and other text on a line of its own."
            )
        };
        list.mistake.get_or_insert(mistake);
    }
    list
}

impl EffectList {
    /// The effects that are not about an argument.
    pub fn others(&self) -> Vec<Effect> {
        let names = self.names.iter().map(|name| effect_named(name));
        let outside = self.outside.iter().cloned().map(Effect::Mutates);
        names.chain(outside).collect()
    }
}

/// `fetch` for `window.fetch` in a list.
fn global_in(place: &str) -> Option<Outside> {
    let name = place.strip_prefix("window.")?;
    Some(Outside::Global { name: name.into() })
}

/// Replaces the names of parameters by positions. A place that does not exist allows nothing.
pub fn resolve_list(list: &WrittenList, parameters: &[Option<&str>]) -> EffectList {
    let mut mistake = list.mistake.clone();
    let mut resolve = |places: &[&String]| -> Vec<Place> {
        let mut found = vec![];
        for place in places {
            if *place == "this" {
                found.push(Place::This);
                continue;
            }
            let is_number = place.bytes().all(|byte| byte.is_ascii_digit());
            let index = if is_number {
                place.parse().ok()
            } else {
                parameters
                    .iter()
                    .position(|&name| name == Some(place.as_str()))
            };
            match index.filter(|&index| index < parameters.len()) {
                Some(index) => found.push(Place::At(index)),
                None => {
                    mistake.get_or_insert_with(|| format!("There is no parameter `{place}` here."));
                }
            }
        }
        found
    };
    let is_global = |place: &&String| global_in(place).is_some();
    let (globals, places): (Vec<_>, Vec<_>) = list.mutates.iter().partition(is_global);
    let (mutates, escapes) = (
        resolve(&places),
        resolve(&list.escapes.iter().collect::<Vec<_>>()),
    );
    EffectList {
        text: list.text.clone(),
        names: list.names.clone(),
        mutates,
        escapes,
        outside: globals
            .into_iter()
            .filter_map(|place| global_in(place))
            .collect(),
        count: parameters.len(),
        mistake,
    }
}

/// An effect that nothing has is a mistake in the name.
pub fn mistake_in(list: &EffectList, named: &IndexSet<String>) -> Option<String> {
    if list.mistake.is_some() {
        return list.mistake.clone();
    }
    let known: Vec<Cow<str>> = EFFECTS
        .iter()
        .map(effect_name)
        .chain(named.iter().map(|name| name.into()))
        .collect();
    let unknown = list
        .names
        .iter()
        .find(|name| !known.iter().any(|known| known == *name))?;
    let similar = known.iter().find(|name| {
        distance(&unknown.to_lowercase(), &name.to_lowercase()) <= (name.chars().count() / 3).max(1)
    });
    let hint = match similar {
        None => format!(
            "These exist: {}. The settings can add more.",
            known.join(", ")
        ),
        Some(similar) => format!("Did you mean `{similar}`?"),
    };
    Some(format!("There is no effect `{unknown}`. {hint}"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tag {
    Pure,
    Effects,
    /// No comment has this. The analysis itself asks for it.
    NoThrow,
}

pub const TAGS: [Tag; 2] = [Tag::Pure, Tag::Effects];

impl Tag {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pure => "pure",
            Self::NoThrow => "noThrow",
            Self::Effects => "effects",
        }
    }
}

/// What a tag asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requirement {
    pub tag: Tag,
    /// For `@effects`.
    pub list: Option<Rc<EffectList>>,
}

impl Requirement {
    pub fn of(tag: Tag) -> Self {
        Self { tag, list: None }
    }

    /// For a message.
    pub fn label(&self) -> String {
        let name = self.tag.name();
        match &self.list {
            Some(list) => format!("{name} {}", list.text).trim_end().to_owned(),
            None => name.to_owned(),
        }
    }

    /// Whether everything that a list allows is fine for a function that has to do what this says.
    fn allows(&self, list: &EffectList, is_called: bool) -> bool {
        let EffectList {
            names,
            mutates,
            escapes,
            outside,
            mistake,
            ..
        } = list;
        let has = |names: &[String], name: &str| names.iter().any(|each| each == name);
        let own = self.list.as_deref();
        let may_be_unknown = own.is_some_and(|own| has(&own.names, "unknown"));
        if mistake.is_some() || (has(names, "unknown") && !may_be_unknown) {
            return false;
        }
        let has_places = !mutates.is_empty() || !escapes.is_empty();
        match self.tag {
            Tag::Pure => names.is_empty() && outside.is_empty() && !has_places,
            Tag::NoThrow => !has(names, "throws"),
            Tag::Effects => own.is_some_and(|own| {
                let is_within =
                    |some: &[Place], all: &[Place]| some.iter().all(|place| all.contains(place));
                // What a callback changes is not an argument of the function that calls it, unless that is looked at.
                let is_place_fine = has(&own.names, "sideEffect")
                    || if is_called {
                        !has_places
                    } else {
                        is_within(mutates, &own.mutates) && is_within(escapes, &own.escapes)
                    };
                let own = own.others();
                is_place_fine && list.others().iter().all(|effect| is_allowed(&own, effect))
            }),
        }
    }
}

/// Whether the tags on a function make sure that it does what another tag asks
/// for. With `is_called`, that other tag is on a function that calls this one.
pub fn covers(tags: &[Requirement], required: &Requirement, is_called: bool) -> bool {
    let lists = || tags.iter().filter_map(|tag| tag.list.as_deref());
    tags.iter().any(|tag| tag.tag == Tag::Pure)
        || lists().any(|list| required.allows(list, is_called))
}

/// Whether the tags on a function make sure that it does not change or keep its arguments.
pub fn leaves_arguments(tags: &[Requirement]) -> bool {
    tags.iter().any(|tag| match &tag.list {
        None => tag.tag == Tag::Pure,
        Some(list) => {
            let may_change = ["sideEffect", "unknown"]
                .iter()
                .any(|effect| list.names.iter().any(|name| name == effect));
            list.mistake.is_none()
                && !may_change
                && list.mutates.is_empty()
                && list.escapes.is_empty()
        }
    })
}

/// What a function with these tags can do at most.
pub fn effects_allowed_by(tags: &[Requirement]) -> Option<Vec<Effect>> {
    if covers(tags, &Requirement::of(Tag::Pure), false) {
        return Some(vec![]);
    }
    let list = tags
        .iter()
        .filter_map(|tag| tag.list.as_deref())
        .find(|list| list.mistake.is_none())?;
    let mut effects: Vec<Effect> = vec![];
    let places = (list.mutates.len() + list.escapes.len() > 0).then_some(Effect::SideEffect);
    for effect in list.others().into_iter().chain(places) {
        if !effects.contains(&effect) {
            effects.push(effect);
        }
    }
    Some(effects)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lists() {
        let list = parse_list("network, mutates( items ), app:log");
        assert_eq!(list.names, ["network", "app:log"]);
        assert_eq!(list.mutates, ["items"]);
        assert_eq!(list.mistake, None);
        for wrong in ["", "a,,b", "a b", "mutates", "mutates(a, b)", "log @pure"] {
            assert!(parse_list(wrong).mistake.is_some(), "{wrong}");
        }
    }

    #[test]
    fn suggests_similar_names() {
        let list = resolve_list(&parse_list("thows"), &[]);
        assert_eq!(
            mistake_in(&list, &IndexSet::new()).unwrap(),
            "There is no effect `thows`. Did you mean `throws`?"
        );
    }

    #[test]
    fn knows_which_tags_cover_others() {
        let tag = |text: &str| Requirement {
            tag: Tag::Effects,
            list: Some(Rc::new(resolve_list(&parse_list(text), &[Some("items")]))),
        };
        assert!(covers(&[tag("log")], &Requirement::of(Tag::NoThrow), false));
        assert!(!covers(
            &[tag("unknown")],
            &Requirement::of(Tag::NoThrow),
            false
        ));
        assert!(leaves_arguments(&[tag("throws")]));
        assert!(!leaves_arguments(&[tag("throws, mutates(items)")]));
        assert!(covers(
            &[tag("mutates(items)")],
            &tag("log, mutates(0)"),
            false
        ));
        assert!(!covers(&[tag("mutates(items)")], &tag("mutates(0)"), true));
    }
}
