use crate::NAMES;

/// A set of errors. A rule looks up its own at every place in the code, so that has to be fast.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Errors(u64);

const _: () = assert!(NAMES.len() <= u64::BITS as usize);

const fn is_same(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}

impl Errors {
    /// Panics if there is no such error. Use it in a `const`, so that it does not compile then.
    pub const fn one(name: &str) -> Self {
        let mut index = 0;
        while index < NAMES.len() {
            if is_same(NAMES[index], name) {
                return Self(1 << index);
            }
            index += 1;
        }
        panic!("there is no error with this name")
    }

    pub fn all() -> Self {
        NAMES.iter().copied().collect()
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn has(self, error: Self) -> bool {
        self.0 & error.0 != 0
    }

    pub fn names(self) -> impl Iterator<Item = &'static str> {
        NAMES
            .iter()
            .copied()
            .filter(move |name| self.has(Self::one(name)))
    }
}

impl<'n> FromIterator<&'n str> for Errors {
    fn from_iter<T: IntoIterator<Item = &'n str>>(names: T) -> Self {
        let errors = names.into_iter().map(Self::one);
        errors.fold(Self::default(), |all, one| Self(all.0 | one.0))
    }
}
