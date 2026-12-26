//! Writes effects as they are in an effect file.

use pure_core::Effect;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::effects::{
    FunctionEffects, ImportEffects, Inside, Moment, ParameterEffects, Place, Positions,
    PromiseEffects, Reason, ValueEffects,
};

fn names(effects: &[Effect]) -> Value {
    effects.iter().map(to_value).collect()
}

impl Place {
    fn to_json(self) -> Value {
        match self {
            Self::At(index) => index.into(),
            Self::This => "this".into(),
            Self::Every => "*".into(),
        }
    }
}

fn to_value(effect: &impl Serialize) -> Value {
    serde_json::to_value(effect).expect("an effect has nothing that JSON has not")
}

fn positions<Item>(all: &Positions<Item>, to_json: impl Fn(&Item) -> Value) -> Value {
    let all = all.0.iter().map(|(place, item)| {
        let key = match place {
            Place::At(index) => index.to_string(),
            Place::This => "this".to_owned(),
            Place::Every => "*".to_owned(),
        };
        (key, to_json(item))
    });
    all.collect::<Map<_, _>>().into()
}

fn inside<Item>(all: &Inside<Item>, to_json: impl Fn(&Item) -> Value) -> Value {
    let all = all.iter().map(|(name, item)| (name.clone(), to_json(item)));
    all.collect::<Map<_, _>>().into()
}

fn promise(promise: &PromiseEffects) -> Value {
    Map::from_iter([("effects".to_owned(), names(&promise.effects))]).into()
}

/// Only the fields that say something.
fn fields<const N: usize>(all: [(&str, Option<Value>); N]) -> Value {
    let all = all
        .into_iter()
        .filter_map(|(name, value)| Some((name.to_owned(), value?)));
    all.collect::<Map<_, _>>().into()
}

fn places(places: Option<&Vec<Place>>) -> Option<Value> {
    Some(places?.iter().map(|place| place.to_json()).collect())
}

impl ParameterEffects {
    fn to_json(&self) -> Value {
        let runs = self.runs.map(|runs| match runs {
            Moment::Now => "now",
            Moment::Later => "later",
        });
        fields([
            ("runs", runs.map(Value::from)),
            ("effects", self.effects.as_deref().map(names)),
            ("promise", self.promise.as_ref().map(promise)),
            (
                "params",
                self.params
                    .as_ref()
                    .map(|params| positions(params, ValueEffects::to_json)),
            ),
            ("returns", self.returns.as_ref().map(|each| each.to_json())),
            (
                "inside",
                self.inside
                    .as_ref()
                    .map(|all| inside(all, |each| each.to_json())),
            ),
        ])
    }
}

impl ValueEffects {
    fn to_json(&self) -> Value {
        match self {
            Self::New => "new".into(),
            Self::Primitive => "primitive".into(),
            Self::Object(object) => object.to_json(),
        }
    }
}

impl FunctionEffects {
    pub fn to_json(&self) -> Value {
        let effects = self.effects.as_ref();
        fields([
            (
                "effects",
                effects.map(|all| all.iter().map(to_value).collect()),
            ),
            (
                "params",
                self.params
                    .as_ref()
                    .map(|params| positions(params, |each| each.to_json())),
            ),
            ("param", self.param.map(Place::to_json)),
            ("new", self.new.map(Value::from)),
            ("passesOn", places(self.passes_on.as_ref())),
            ("passesOnInside", places(self.passes_on_inside.as_ref())),
            ("rest", self.rest.map(Value::from)),
            ("returns", self.returns.as_ref().map(ValueEffects::to_json)),
            ("keeps", places(self.keeps.as_ref())),
            ("keepsInside", places(self.keeps_inside.as_ref())),
            ("promise", self.promise.as_ref().map(promise)),
            (
                "inside",
                self.inside
                    .as_ref()
                    .map(|all| inside(all, ValueEffects::to_json)),
            ),
            ("optional", self.optional.map(Value::from)),
            ("reviewed", self.reviewed.as_deref().map(Value::from)),
            (
                "generated",
                self.generated.as_ref().map(|each| each.to_json()),
            ),
        ])
    }
}

fn reasons(all: &[Reason]) -> Value {
    serde_json::to_value(all).expect("it only has texts and numbers")
}

impl ImportEffects {
    pub fn to_json(&self) -> Value {
        let hidden: Value = self.hidden.iter().map(String::as_str).collect();
        fields([
            ("effects", Some(names(&self.effects))),
            ("hidden", (!self.hidden.is_empty()).then_some(hidden)),
            (
                "reasons",
                (!self.reasons.is_empty()).then(|| reasons(&self.reasons)),
            ),
            ("reviewed", self.reviewed.as_deref().map(Value::from)),
        ])
    }
}
