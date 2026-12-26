//! What one thread found in the code, in a form that others can read. Threads
//! have the same files, but each has its own nodes.

use std::cell::OnceCell;
use std::rc::Rc;
use std::sync::Arc;

use indexmap::IndexMap;
use pure_typescript::{File, Node};
use rustc_hash::{FxBuildHasher, FxHashMap};

use crate::context::Context;
use crate::together::{Parts, Worker};

/// How many files each part of a search through the project has.
pub const PART: usize = 16;

/// A node in one of the files of a [`Writer`].
#[derive(Clone, Copy, Debug)]
pub struct Place {
    file: u32,
    index: u32,
}

/// Makes places of nodes.
pub struct Writer<'a> {
    context: Context<'a>,
    known: FxHashMap<*const File, u32>,
    files: Vec<String>,
}

impl<'a> Writer<'a> {
    pub fn new(context: Context<'a>) -> Self {
        Self {
            context,
            known: FxHashMap::default(),
            files: vec![],
        }
    }

    pub fn place(&mut self, node: Node<'a>) -> Place {
        let file = *self.known.entry(node.file).or_insert_with(|| {
            let name = &node.file.file_name;
            let own = self.context.program.file(name);
            // Another thread would find something else there.
            assert!(
                own.is_some_and(|own| std::ptr::eq(own, node.file)),
                "{name} is from another program"
            );
            self.files.push(name.clone());
            u32::try_from(self.files.len() - 1).expect("there are fewer files")
        });
        let index = node.index();
        Place { file, index }
    }

    pub fn write<Item: Portable<'a>>(&mut self, items: Vec<Item>) -> Vec<Item::Stored> {
        items.into_iter().map(|item| item.store(self)).collect()
    }

    pub fn write_all<Item: Portable<'a>>(
        &mut self,
        items: IndexMap<&'a str, Vec<Item>, FxBuildHasher>,
    ) -> Stored<Item::Stored> {
        let items = items.into_iter();
        items
            .map(|(name, items)| (name.into(), self.write(items)))
            .collect()
    }

    /// The names of the files, for a [`Reader`].
    pub fn finish(self) -> Vec<String> {
        self.files
    }
}

/// Finds the nodes for places.
pub struct Reader<'a> {
    context: Context<'a>,
    files: Vec<(String, OnceCell<&'a File>)>,
}

impl<'a> Reader<'a> {
    pub fn new(context: Context<'a>, files: &[String]) -> Self {
        let files = files.iter().map(|name| (name.clone(), OnceCell::new()));
        Self {
            context,
            files: files.collect(),
        }
    }

    pub fn context(&self) -> Context<'a> {
        self.context
    }

    pub fn node(&self, place: Place) -> Node<'a> {
        let (name, file) = &self.files[place.file as usize];
        let file = file.get_or_init(|| {
            let file = self.context.program.file(name);
            file.expect("all threads have the same files")
        });
        file.node_at(place.index)
    }

    pub fn read<Item: Portable<'a>>(&self, items: &[Item::Stored]) -> Vec<Item> {
        items.iter().map(|item| Item::load(item, self)).collect()
    }
}

/// Something with nodes that another thread can get.
pub trait Portable<'a>: Sized {
    type Stored: Send + Sync;
    fn store(self, writer: &mut Writer<'a>) -> Self::Stored;
    fn load(stored: &Self::Stored, reader: &Reader<'a>) -> Self;
}

impl<'a> Portable<'a> for Node<'a> {
    type Stored = Place;

    fn store(self, writer: &mut Writer<'a>) -> Place {
        writer.place(self)
    }

    fn load(stored: &Place, reader: &Reader<'a>) -> Self {
        reader.node(*stored)
    }
}

impl<'a, Item: Portable<'a>> Portable<'a> for Option<Item> {
    type Stored = Option<Item::Stored>;

    fn store(self, writer: &mut Writer<'a>) -> Self::Stored {
        self.map(|item| item.store(writer))
    }

    fn load(stored: &Self::Stored, reader: &Reader<'a>) -> Self {
        stored.as_ref().map(|item| Item::load(item, reader))
    }
}

impl<'a, One: Portable<'a>, Other: Portable<'a>> Portable<'a> for (One, Other) {
    type Stored = (One::Stored, Other::Stored);

    fn store(self, writer: &mut Writer<'a>) -> Self::Stored {
        (self.0.store(writer), self.1.store(writer))
    }

    fn load((one, other): &Self::Stored, reader: &Reader<'a>) -> Self {
        (One::load(one, reader), Other::load(other, reader))
    }
}

/// What a part of the files has under each name.
pub type Stored<Item> = IndexMap<Box<str>, Vec<Item>, FxBuildHasher>;

/// For each name, a number, and where it is: which part, and the position there.
pub type Index = FxHashMap<Box<str>, (usize, Vec<(usize, usize)>)>;

/// Makes an index of one kind of names.
pub type ToIndex<Part> = fn(&[Arc<Part>]) -> Index;

pub fn index_of<'p, Item: 'p>(parts: impl Iterator<Item = &'p Stored<Item>>) -> Index {
    let mut index = Index::default();
    for (part, names) in parts.enumerate() {
        for (position, name) in names.keys().enumerate() {
            if let Some((_, places)) = index.get_mut(name) {
                places.push((part, position));
            } else {
                let number = index.len();
                index.insert(name.clone(), (number, vec![(part, position)]));
            }
        }
    }
    index
}

/// What threads find in parts of the files, and what they need to look something up in it.
pub struct Search<Part> {
    parts: Parts<Part>,
    indexes: Parts<Index>,
}

impl<Part> Default for Search<Part> {
    fn default() -> Self {
        Self {
            parts: Parts::default(),
            indexes: Parts::default(),
        }
    }
}

impl<Part> Search<Part> {
    /// Gives the parts, and an index for each of `kinds`. `worker` says where to start.
    pub fn run(
        &self,
        worker: &Worker,
        count: usize,
        work: impl Fn(usize) -> Part,
        kinds: &[ToIndex<Part>],
    ) -> (Rc<[Arc<Part>]>, Vec<Arc<Index>>) {
        let parts = self.parts.all(count, worker.first_of(count), work);
        let first = worker.first_of(kinds.len());
        let to_index = |kind: usize| kinds[kind](&parts);
        let indexes = self.indexes.all(kinds.len(), first, to_index);
        (parts.into(), indexes)
    }
}

/// Everything in the project under each name. A thread only makes nodes of what it asks for.
pub struct Named<'a, Part, Item: Portable<'a>> {
    parts: Rc<[Arc<Part>]>,
    readers: Rc<[Reader<'a>]>,
    index: Arc<Index>,
    of: fn(&Part) -> &Stored<Item::Stored>,
    known: Vec<OnceCell<Vec<Item>>>,
    /// What was only found when all parts were there.
    later: IndexMap<&'a str, Vec<Item>, FxBuildHasher>,
}

impl<'a, Part, Item: Portable<'a> + Clone> Named<'a, Part, Item> {
    pub fn new(
        parts: Rc<[Arc<Part>]>,
        readers: Rc<[Reader<'a>]>,
        index: Arc<Index>,
        of: fn(&Part) -> &Stored<Item::Stored>,
    ) -> Self {
        let known = index.iter().map(|_| OnceCell::new()).collect();
        Self {
            parts,
            readers,
            index,
            of,
            known,
            later: IndexMap::default(),
        }
    }

    /// Has to come before the first question.
    pub fn with(self, later: IndexMap<&'a str, Vec<Item>, FxBuildHasher>) -> Self {
        Self { later, ..self }
    }

    pub fn get(&self, name: &str) -> Option<&Vec<Item>> {
        let later = self.later.get(name);
        let Some((number, places)) = self.index.get(name) else {
            return later;
        };
        Some(self.known[*number].get_or_init(|| {
            let found = places.iter().flat_map(|&(part, position)| {
                self.readers[part].read(&(self.of)(&self.parts[part])[position])
            });
            found.chain(later.into_iter().flatten().cloned()).collect()
        }))
    }

    /// Everything, in the order of the names.
    pub fn all(&self) -> impl Iterator<Item = &Item> {
        self.all_named(|_| true)
    }

    /// Everything with a name that passes a test, in the order of the names.
    pub fn all_named(&self, test: impl Fn(&str) -> bool) -> impl Iterator<Item = &Item> {
        let later = self.later.keys().copied();
        let mut names: Vec<_> = self.index.keys().map(|name| &**name).chain(later).collect();
        names.retain(|name| test(name));
        names.sort_unstable();
        names.dedup();
        names
            .into_iter()
            .filter_map(|name| self.get(name))
            .flatten()
    }

    pub fn contains_key(&self, name: &str) -> bool {
        self.index.contains_key(name) || self.later.contains_key(name)
    }
}
