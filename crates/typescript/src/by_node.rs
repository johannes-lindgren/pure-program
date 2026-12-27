//! Answers about the nodes of a program.

use std::cell::{Cell, RefCell};

use rustc_hash::FxHashMap;

use crate::ast::{File, Node};
use crate::memory::Memory;
use crate::stack::check_depth;

/// Does the same as a [`Memory`] for nodes, but much faster where many nodes of a file are asked about.
pub(crate) struct ByNode<'a, Answer> {
    /// For each file, where the answer is by the index of the node, from 1. 0 stands for none. An answer
    /// is larger, and most nodes of a library have none.
    files: RefCell<Vec<Vec<u32>>>,
    answers: RefCell<Vec<Answer>>,
    places: RefCell<FxHashMap<*const File, usize>>,
    /// The file of the last question, which the next one is mostly about too.
    last: Cell<Option<(*const File, usize)>>,
    /// For functions that are not in the code.
    made: Memory<Node<'a>, Answer>,
}

impl<Answer> Default for ByNode<'_, Answer> {
    fn default() -> Self {
        Self {
            files: RefCell::default(),
            answers: RefCell::default(),
            places: RefCell::default(),
            last: Cell::default(),
            made: Memory::default(),
        }
    }
}

impl<'a, Answer: Clone> ByNode<'a, Answer> {
    fn place_of(&self, file: &'a File) -> Option<usize> {
        let file: *const File = file;
        if let Some((last, place)) = self.last.get()
            && last == file
        {
            return Some(place);
        }
        let place = *self.places.borrow().get(&file)?;
        self.last.set(Some((file, place)));
        Some(place)
    }

    pub fn known(&self, node: &Node<'a>) -> Option<Answer> {
        check_depth();
        if node.is_made() {
            return self.made.known(node);
        }
        let place = self.place_of(node.file)?;
        let at = self.files.borrow()[place][node.index() as usize].checked_sub(1)?;
        Some(self.answers.borrow()[at as usize].clone())
    }

    pub fn is_known(&self, node: &Node<'a>) -> bool {
        self.known(node).is_some()
    }

    pub fn know(&self, node: Node<'a>, answer: Answer) {
        if node.is_made() {
            return self.made.know(node, answer);
        }
        let mut files = self.files.borrow_mut();
        let place = self.place_of(node.file).unwrap_or_else(|| {
            files.push(vec![0; node.file.count_of_nodes()]);
            self.places.borrow_mut().insert(node.file, files.len() - 1);
            files.len() - 1
        });
        let mut answers = self.answers.borrow_mut();
        let at = &mut files[place][node.index() as usize];
        if let Some(known) = at.checked_sub(1) {
            answers[known as usize] = answer;
        } else {
            answers.push(answer);
            *at = answers.len() as u32;
        }
    }

    /// `ask` can ask other questions of the same kind.
    pub fn get(&self, node: Node<'a>, ask: impl FnOnce() -> Answer) -> Answer {
        if let Some(known) = self.known(&node) {
            return known;
        }
        let answer = ask();
        self.know(node, answer.clone());
        answer
    }
}
