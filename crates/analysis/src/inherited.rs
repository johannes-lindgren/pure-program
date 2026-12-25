//! What every object, list or function has from its prototype.

/// The prototypes that an object can have, as far as its type tells.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Prototype {
    Object,
    Array,
    Function,
}

impl Prototype {
    pub const ALL: [Self; 3] = [Self::Object, Self::Array, Self::Function];

    /// Whether it has a function with this name.
    pub fn has_method(self, name: &str) -> bool {
        match self {
            Self::Object => matches!(
                name,
                "__defineGetter__"
                    | "__defineSetter__"
                    | "__lookupGetter__"
                    | "__lookupSetter__"
                    | "constructor"
                    | "hasOwnProperty"
                    | "isPrototypeOf"
                    | "propertyIsEnumerable"
                    | "toLocaleString"
                    | "toString"
                    | "valueOf"
            ),
            Self::Array => matches!(
                name,
                "at" | "concat"
                    | "constructor"
                    | "copyWithin"
                    | "entries"
                    | "every"
                    | "fill"
                    | "filter"
                    | "find"
                    | "findIndex"
                    | "findLast"
                    | "findLastIndex"
                    | "flat"
                    | "flatMap"
                    | "forEach"
                    | "includes"
                    | "indexOf"
                    | "join"
                    | "keys"
                    | "lastIndexOf"
                    | "map"
                    | "pop"
                    | "push"
                    | "reduce"
                    | "reduceRight"
                    | "reverse"
                    | "shift"
                    | "slice"
                    | "some"
                    | "sort"
                    | "splice"
                    | "toLocaleString"
                    | "toReversed"
                    | "toSorted"
                    | "toSpliced"
                    | "toString"
                    | "unshift"
                    | "values"
                    | "with"
            ),
            Self::Function => {
                matches!(name, "apply" | "bind" | "call" | "constructor" | "toString")
            }
        }
    }

    pub fn has(self, name: &str) -> bool {
        self.has_method(name)
            || match self {
                Self::Object => name == "__proto__",
                Self::Array => name == "length",
                Self::Function => matches!(name, "arguments" | "caller" | "length" | "name"),
            }
    }
}

/// Whether every function has a property with this name.
pub fn is_of_every_function(name: &str) -> bool {
    Prototype::Function.has(name) || Prototype::Object.has(name)
}

/// Whether every object has this, so that it is shared by all of them.
pub fn is_inherited(name: &str) -> bool {
    name == "prototype" || Prototype::ALL.iter().any(|prototype| prototype.has(name))
}

/// Whether this is a method of all such objects that changes them or calls something: `push`, or `call` for a function.
pub fn is_inherited_action(name: &str, prototypes: &[Prototype]) -> bool {
    let only_reads = matches!(
        name,
        "at" | "concat"
            | "entries"
            | "flat"
            | "includes"
            | "indexOf"
            | "join"
            | "keys"
            | "lastIndexOf"
            | "slice"
            | "toReversed"
            | "toSpliced"
            | "valueOf"
            | "values"
            | "with"
    ) || name.starts_with("has")
        || name.starts_with("is")
        || name.starts_with("propertyIs")
        || name.ends_with("String");
    prototypes.iter().any(|prototype| prototype.has_method(name))
        && !only_reads
        // `Object("text")` and `Array(1)` do nothing.
        && (name != "constructor" || prototypes.contains(&Prototype::Function))
}
