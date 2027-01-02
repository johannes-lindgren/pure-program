//! Uses of what has effects that the effect file of its own package leaves out. The error belongs to `correctness`.

use pure_analysis::{LeftOut, declared_name};
use pure_correctness::WRONG_EFFECTS;
use pure_typescript::SyntaxKind as K;
use rustc_hash::FxHashSet;

use crate::rule::FileContext;

fn message_for(specifier: &str, subject: &str, left_out: &[LeftOut]) -> String {
    let names: Vec<_> = left_out
        .iter()
        .map(|left_out| format!("`{}`", declared_name(&left_out.effect)))
        .collect();
    let names = match &*names {
        [name] => format!("the effect {name}"),
        _ => format!("the effects {}", names.join(", ")),
    };
    let reason = left_out
        .iter()
        .find_map(|left_out| left_out.reason.as_ref());
    let reason = reason.map_or(String::new(), |reason| {
        format!(
            ", because it {} ({}:{})",
            reason.text, reason.file, reason.line
        )
    });
    format!(
        "The effect file of `{specifier}` is wrong: it does not say that {subject} has {names}{reason}. Until that is corrected in `{specifier}`, describe it in `effects` of the config."
    )
}

pub fn check(context: &FileContext) {
    let purity = context.purity;
    let mut is_used = false;
    for specifier in context.file.imports() {
        // Most packages say nothing about themselves, and their code is only read if something needs it.
        if !purity.uses_shipped(specifier) {
            continue;
        }
        is_used = true;
        let left_out = purity.left_out_of_import(specifier);
        if !left_out.is_empty() {
            let message = message_for(specifier.text(), "importing it", &left_out);
            context.report_error(WRONG_EFFECTS, specifier, message);
        }
    }
    if !is_used {
        return;
    }
    let mut reported = FxHashSet::default();
    let is_skipped = |kind: K| kind.is_type_node() || kind == K::ImportDeclaration;
    for node in context.file.root().walk(|node| !is_skipped(node.kind())) {
        if !matches!(node.kind(), K::Identifier | K::PropertyAccessExpression) {
            continue;
        }
        let Some((specifier, name, left_out)) = purity.left_out_of(node) else {
            continue;
        };
        // One is enough to find the others.
        if reported.insert((specifier.clone(), name.clone())) {
            let message = message_for(&specifier, &format!("`{name}`"), &left_out);
            context.report_error(WRONG_EFFECTS, node, message);
        }
    }
}
