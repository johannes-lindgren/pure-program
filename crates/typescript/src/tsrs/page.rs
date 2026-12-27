//! Content mappers in a browser, where no process can start: the page has the mapper, and runs it when it is asked.
//! The other side is in `docs/.vitepress/playground`.

use std::cell::OnceCell;
use std::panic::catch_unwind;
use std::sync::Arc;

use tsrs_ast::{
    MappedDiagnosticDirective, MappedDiagnosticDirectivePolicy, new_external_diagnostic,
};
use tsrs_contentmapper::{
    DiagnosticDirectivePolicy, DiagnosticDirectives, Error, Host, Mapper, OptionDiagnostic,
    Project, ProjectSpec, ProtocolJson, Request, Timings, TransformResult, TransformResultFiles,
};
use tsrs_core::json::Value;
use tsrs_core::{Locale, TextRange, alloc_str, json};
use tsrs_diagnostics::Category;

use crate::sandbox;
use crate::session::{Engine, Session};

/// There is one mapper, whatever the `tsconfig.json` names, and it has no options.
pub(super) struct PageMappers;

fn error(message: impl Into<String>) -> Error {
    Error::Other(message.into())
}

/// The page gives positions in bytes, and these are in the text.
fn range(start: i64, end: i64) -> Result<TextRange, Error> {
    match (u32::try_from(start), u32::try_from(end)) {
        (Ok(start), Ok(end)) if start <= end => Ok(TextRange::new(start, end)),
        _ => Err(error("the content mapper gave a wrong position")),
    }
}

fn directives_of(
    directives: &DiagnosticDirectives,
    source: &'static str,
) -> Result<Vec<MappedDiagnosticDirective>, Error> {
    let unused = &directives.unused_expect_directive_diagnostics;
    let mut result = vec![];
    for directive in &directives.directives {
        let original_end = directive.original_start + directive.original_length;
        let mut mapped = MappedDiagnosticDirective {
            original_range: range(directive.original_start, original_end)?,
            virtual_range: range(directive.virtual_start, directive.virtual_end)?,
            policy: MappedDiagnosticDirectivePolicy::Ignore,
            source,
            ..MappedDiagnosticDirective::default()
        };
        if directive.policy == DiagnosticDirectivePolicy::EXPECT {
            let index = usize::try_from(directive.unused_expect_directive_index.unwrap_or(0));
            let unused = index.ok().and_then(|index| unused.get(index));
            let unused = unused.ok_or_else(|| error("the content mapper gave no message"))?;
            mapped.policy = MappedDiagnosticDirectivePolicy::Expect;
            mapped.unused_code = unused.code;
            mapped.unused_message_text = alloc_str(&unused.message_text);
        }
        result.push(mapped);
    }
    result.sort_by_key(|directive| directive.virtual_range.pos());
    Ok(result)
}

fn transform(request: &Request<'_>) -> Result<TransformResultFiles, Error> {
    let question = serde_json::json!({ "fileName": request.file_name, "content": request.content })
        .to_string();
    let answer = sandbox::transform(&question).ok_or_else(|| error("the content mapper failed"))?;
    let answer = json::unmarshal(&answer).map_err(error)?;
    // The protocol gives this once, before the first file. It is shown with the errors of the mapper.
    let source = match &answer {
        Value::Object(members) => match members.get("diagnosticSource") {
            Some(Value::String(source)) => alloc_str(source),
            _ => return Err(error("the content mapper has no name")),
        },
        _ => return Err(error("the content mapper gave no object")),
    };
    let TransformResult {
        mapped_output: output,
        diagnostics,
        ..
    } = TransformResult::unmarshal_json(answer, "").map_err(error)?;
    let diagnostics = diagnostics.iter().map(|found| {
        let place = range(found.start, found.start + found.length)?;
        let text = &found.message_text;
        Ok(new_external_diagnostic(
            None,
            place,
            source,
            Category::Error,
            found.code,
            text,
        ))
    });
    Ok(TransformResultFiles {
        mappings: Some(tsrs_spanmap::from_tuples(&output.mappings).map_err(error)?),
        diagnostics: diagnostics.collect::<Result<_, Error>>()?,
        diagnostic_directives: match &output.diagnostic_directives {
            Some(directives) => directives_of(directives, source)?,
            None => vec![],
        },
        text: output.text,
        virtual_extension: output.extension,
        ..TransformResultFiles::default()
    })
}

impl Project for PageMappers {
    fn refresh(&self) -> Result<(), Error> {
        Ok(())
    }

    fn identities(&self) -> Result<Vec<String>, Error> {
        Ok(vec![])
    }

    fn identity(&self, mapper: &Mapper) -> Result<String, Error> {
        Ok(mapper.identity())
    }

    fn watched_files(&self) -> Result<Vec<String>, Error> {
        Ok(vec![])
    }

    fn diagnostics(&self) -> Vec<OptionDiagnostic> {
        vec![]
    }

    fn transform(&self, _: &Mapper, request: Request<'_>) -> Result<TransformResultFiles, Error> {
        transform(&request)
    }

    fn close(&self) -> Result<(), Error> {
        Ok(())
    }
}

impl Host for PageMappers {
    fn timings(&self) -> Timings {
        Timings::default()
    }

    fn project(&self, _: ProjectSpec) -> Option<Arc<dyn Project>> {
        Some(Arc::new(Self))
    }

    fn acquire(&self, _: &[&Mapper]) -> Box<dyn Fn() + Send + Sync> {
        Box::new(|| {})
    }

    fn set_locale(&self, _: Locale) {}

    fn transform(
        &self,
        _: &'static Mapper,
        request: Request<'_>,
    ) -> Result<TransformResultFiles, Error> {
        transform(&request)
    }

    fn close(&self) -> Result<(), Error> {
        Ok(())
    }
}

fn answer(length: usize) -> Option<Vec<u8>> {
    thread_local! {
        static SESSION: OnceCell<Session> = const { OnceCell::new() };
    }
    let question = String::from_utf8(sandbox::take(length)).ok()?;
    let (method, content) = question.split_once('\n')?;
    SESSION.with(|session| {
        if session.get().is_none() {
            let _ = session.set(Session::start(&Engine::Tsrs, "/").ok()?);
        }
        session.get()?.request(method, content).ok()
    })
}

/// The mapper has to parse code, and asks this through the API of TypeScript while [`sandbox::transform`] runs. The
/// question has this length, and is a method, a line break, and JSON. Returns whether there is an answer.
#[unsafe(no_mangle)]
extern "C" fn ask_typescript(length: usize) -> bool {
    let answer = catch_unwind(|| answer(length)).ok().flatten();
    answer.is_some_and(|answer| {
        sandbox::give(&answer);
        true
    })
}
