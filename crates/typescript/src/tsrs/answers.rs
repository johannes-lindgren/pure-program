//! Answers the questions of a thread. Each comes from the same function of tsrs that its API calls.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::sync::Arc;

use tsrs_ast::{
    Diagnostic as RawDiagnostic, SourceFile, SourceFileLike, Symbol as RawSymbol, SymbolFlags,
    get_source_file_of_symbol, get_symbol_id,
};
use tsrs_checker::{Checker, LiteralValue, Type as RawType, TypeFormatFlags};
use tsrs_compiler::Program as RawProgram;
use tsrs_compiler::diagnosticwriter::{
    FileLike, diagnostic_file, diagnostic_loc, diagnostic_message_chain,
};
use tsrs_core::context::Context;
use tsrs_core::stringutil::js_string_for_json;
use tsrs_core::{P, utf16_len};

use super::host::Texts;
use super::project::{Seat, SharedProject};
use crate::ast::File;
use crate::program::{DEPRECATED, Diagnostic};
use crate::types::Literal;

/// A project, and the type checker of one thread.
pub(crate) struct Direct {
    project: SharedProject,
    /// Nothing after the program was released.
    seat: RefCell<Option<Seat>>,
}

/// Which errors of a project there are, apart from those that are about types.
fn setup_errors(program: &'static RawProgram) -> impl Iterator<Item = P<RawDiagnostic>> {
    let context = Context::background();
    let config = program.get_config_file_parsing_diagnostics();
    let options = program.get_program_diagnostics();
    let syntax = program.get_syntactic_diagnostics(&context, None);
    config.into_iter().chain(options).chain(syntax)
}

fn diagnostic(raw: P<RawDiagnostic>) -> Diagnostic {
    let file = diagnostic_file(raw);
    let place = file.as_ref().map(|file| {
        let place = diagnostic_loc(raw);
        let length = u32::try_from(file.text().len()).unwrap_or(u32::MAX);
        let start = place.source_pos().unwrap_or(0).min(length);
        let end = place.source_end().unwrap_or(start).min(length).max(start);
        [start, end].map(|position| match file {
            FileLike::SourceFile(source) => {
                let positions = source.get_position_map();
                positions.utf8_to_utf16(position)
            }
            other => utf16_len(&other.text()[..position as usize]),
        })
    });
    let [pos, end] = place.unwrap_or_default();
    let all = |raw: &[P<RawDiagnostic>]| raw.iter().map(|&each| diagnostic(each)).collect();
    Diagnostic {
        file_name: file.map(|file| file.file_name().to_owned()),
        pos,
        end,
        text: raw.localize().to_string(),
        code: u32::try_from(raw.code()).unwrap_or(0),
        message_chain: all(&diagnostic_message_chain(raw)),
        related_information: all(raw.related_information()),
    }
}

impl Direct {
    pub fn new(project: SharedProject, thread: usize) -> Self {
        let seat = project.seat(thread);
        Self {
            project,
            seat: RefCell::new(Some(seat)),
        }
    }

    pub fn with_changes(&self, changes: Texts) -> Result<Self, String> {
        let (project, seat) = self.project.with_changes(changes)?;
        Ok(Self {
            project,
            seat: RefCell::new(Some(seat)),
        })
    }

    /// Nothing can be asked afterwards.
    pub fn release(&self) {
        *self.seat.borrow_mut() = None;
    }

    pub fn project(&self) -> &SharedProject {
        &self.project
    }

    pub fn program(&self) -> &'static RawProgram {
        self.project.program()
    }

    /// Everything that is read from a type or a symbol of tsrs has to be read in here, because
    /// it is gone after the release.
    pub fn with<Answer>(&self, work: impl FnOnce(&mut Checker) -> Answer) -> Answer {
        let mut seat = self.seat.borrow_mut();
        let seat = seat.as_mut().expect("the program is not released yet");
        seat.with(work)
    }

    pub fn source(&self, name: &str) -> Option<P<SourceFile>> {
        self.program().get_source_file(name)
    }

    pub fn file(&self, source: P<SourceFile>) -> Option<Arc<File>> {
        self.project.file(source)
    }

    pub fn read_code(&self) {
        self.project.read_code();
    }

    pub fn setup_diagnostics(&self) -> Vec<Diagnostic> {
        setup_errors(self.program()).map(diagnostic).collect()
    }

    /// What is wrong with the types in a file.
    pub fn type_errors_in(&self, source: P<SourceFile>) -> Vec<Diagnostic> {
        let context = Context::background();
        let program = self.program();
        let found = self.with(|checker| {
            program.get_semantic_diagnostics_with_checker(&context, checker, source)
        });
        found.into_iter().map(diagnostic).collect()
    }

    /// Other suggestions are only for editors.
    pub fn deprecated_uses(&self, source: P<SourceFile>) -> Vec<Diagnostic> {
        let context = Context::background();
        let found = self.with(|checker| checker.get_suggestion_diagnostics(&context, source));
        let is_meant = |raw: &P<RawDiagnostic>| {
            u32::try_from(raw.code()).is_ok_and(|code| DEPRECATED.contains(&code))
        };
        found.into_iter().filter(is_meant).map(diagnostic).collect()
    }

    /// What this checker has found that is not about a file.
    pub fn global_errors(&self) -> Vec<Diagnostic> {
        // Then the project only refers to others, and needs no standard library.
        if self.program().get_source_files().is_empty() {
            return vec![];
        }
        let found = self.with(Checker::get_global_diagnostics);
        let found = found.into_iter().filter(|error| error.file().is_none());
        found.map(diagnostic).collect()
    }
}

pub(crate) fn literal(value: LiteralValue) -> Literal {
    match value {
        LiteralValue::String(text) => Literal::Text(js_string_for_json(text).into_owned()),
        LiteralValue::Number(number) => Literal::Number(number.0),
        LiteralValue::Boolean(value) => Literal::Boolean(value),
        LiteralValue::BigInt(number) => Literal::BigInt(number.to_string()),
    }
}

/// As TypeScript shows it in an error.
pub(crate) fn text_of(checker: &mut Checker, r#type: P<RawType>) -> String {
    let flags = TypeFormatFlags::AllowUniqueESSymbolType
        | TypeFormatFlags::UseAliasDefinedOutsideCurrentScope;
    checker.type_to_string_ex_exported(r#type, None, flags, None)
}

/// Whether it only exists in one file, and not in the types of a program.
fn is_of_file(symbol: P<RawSymbol>) -> bool {
    !symbol.flags().intersects(SymbolFlags::Transient)
        && get_source_file_of_symbol(symbol).is_some_and(|file| !file.is_content_mapped())
}

/// In the order of the code.
fn compare_in_file(left: P<RawSymbol>, right: P<RawSymbol>) -> Ordering {
    let start = |symbol: P<RawSymbol>| symbol.declarations().first().map(|first| first.pos());
    let by_place = match (start(left), start(right)) {
        (Some(left), Some(right)) => left.cmp(&right),
        (left, right) => right.is_some().cmp(&left.is_some()),
    };
    by_place
        .then_with(|| left.name().cmp(right.name()))
        .then_with(|| get_symbol_id(left).0.cmp(&get_symbol_id(right).0))
}

/// The symbols of a table that belongs to `owner`, which has no order itself.
pub(crate) fn in_order(
    checker: &mut Checker,
    owner: P<RawSymbol>,
    mut symbols: Vec<P<RawSymbol>>,
) -> Vec<P<RawSymbol>> {
    if is_of_file(owner) {
        symbols.sort_by(|&left, &right| compare_in_file(left, right));
    } else {
        sort(checker, &mut symbols);
    }
    symbols
}

pub(crate) fn sort(checker: &mut Checker, symbols: &mut [P<RawSymbol>]) {
    symbols.sort_by(|&left, &right| checker.compare_symbols_exported(Some(left), Some(right)));
}
