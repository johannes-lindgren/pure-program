//! Tells tsrs where the imports of a program lead, instead of letting it look for the files.

use std::sync::Arc;

use rustc_hash::FxHashMap;
use tsrs_compiler::CreateModuleResolver;
use tsrs_core::{P, ResolutionMode, alloc_str, tspath};
use tsrs_module::{
    DiagAndArgs, ResolutionData, ResolvedModule, ResolvedModuleBuilder, ResolvedProjectReference,
    ResolvedTypeReferenceDirective, Resolver, new_resolver,
};

use crate::program::Resolution;

type Found = Result<(P<ResolvedModule>, Vec<DiagAndArgs>), String>;
type Modes = Vec<(Option<i32>, P<ResolvedModule>)>;

/// By folder and name, and then by the mode, if that matters. Anything else leads nowhere.
#[derive(Clone)]
pub(super) struct Resolutions(Arc<FxHashMap<String, FxHashMap<String, Modes>>>);

fn module_at(path: Option<&String>) -> P<ResolvedModule> {
    let Some(path) = path else {
        return P::new(ResolvedModule::default());
    };
    let path = alloc_str(path);
    let module = ResolvedModuleBuilder {
        resolved_file_name: path,
        extension: tspath::try_get_extension_from_path(path),
        is_external_library_import: path.contains("/node_modules/"),
        is_custom_resolution: true,
        ..ResolvedModuleBuilder::default()
    };
    P::new(module.finish())
}

impl Resolutions {
    pub fn new(resolutions: &[Resolution]) -> Self {
        let mut found: FxHashMap<String, FxHashMap<String, Modes>> = FxHashMap::default();
        for each in resolutions {
            let mode = each
                .resolution_mode
                .and_then(|mode| i32::try_from(mode).ok());
            let module = module_at(each.result.resolved_file_name.as_ref());
            let folder = found.entry(each.containing_directory.clone()).or_default();
            let modes = folder.entry(each.module_name.clone()).or_default();
            modes.push((mode, module));
        }
        Self(Arc::new(found))
    }

    pub fn factory(self) -> CreateModuleResolver {
        Arc::new(move |options| {
            Box::new(Known {
                resolutions: self.clone(),
                types: Box::new(new_resolver(options)),
            })
        })
    }

    fn find(&self, name: &str, folder: &str, mode: ResolutionMode) -> P<ResolvedModule> {
        let modes = self.0.get(folder).and_then(|names| names.get(name));
        let fits = |known: Option<i32>| known.is_none_or(|known| known == mode.0);
        let found = modes.and_then(|modes| modes.iter().find(|(known, _)| fits(*known)));
        found.map_or_else(|| module_at(None), |&(_, module)| module)
    }
}

struct Known<'r> {
    resolutions: Resolutions,
    /// Only for `/// <reference types="..." />`.
    types: Box<dyn Resolver + 'r>,
}

impl Resolver for Known<'_> {
    fn resolve_module_name(
        &self,
        name: &str,
        from_file: &str,
        mode: ResolutionMode,
        _: Option<&dyn ResolvedProjectReference>,
    ) -> Found {
        let folder = tspath::get_directory_path(from_file);
        Ok((self.resolutions.find(name, &folder, mode), vec![]))
    }

    fn resolve_module_name_from_directory(
        &self,
        name: &str,
        folder: &str,
        mode: ResolutionMode,
    ) -> Found {
        Ok((self.resolutions.find(name, folder, mode), vec![]))
    }

    fn resolve_type_reference_directive(
        &self,
        name: &str,
        from_file: &str,
        mode: ResolutionMode,
        redirected: Option<&dyn ResolvedProjectReference>,
    ) -> (P<ResolvedTypeReferenceDirective>, Vec<DiagAndArgs>) {
        self.types
            .resolve_type_reference_directive(name, from_file, mode, redirected)
    }

    fn get_resolution_data(&self) -> P<ResolutionData> {
        self.types.get_resolution_data()
    }
}
