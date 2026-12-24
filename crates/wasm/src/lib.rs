//! Exposes `pure-core` to JavaScript. Holds no logic of its own.

use pure_core::{Analyzer, FunctionFacts, FunctionId, Host};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    /// An object with a `facts(id)` method.
    pub type JsHost;

    #[wasm_bindgen(method, catch)]
    fn facts(this: &JsHost, function: u32) -> Result<JsValue, JsValue>;
}

impl Host for JsHost {
    type Error = JsValue;

    fn facts(&self, FunctionId(id): FunctionId) -> Result<FunctionFacts, JsValue> {
        let facts = JsHost::facts(self, id)?;
        Ok(serde_wasm_bindgen::from_value(facts)?)
    }
}

#[wasm_bindgen]
pub struct WasmAnalyzer(Analyzer<JsHost>);

#[wasm_bindgen]
impl WasmAnalyzer {
    #[wasm_bindgen(constructor)]
    pub fn new(host: JsHost) -> Self {
        Self(Analyzer::new(host))
    }

    #[wasm_bindgen(js_name = purityOf)]
    pub fn purity_of(&mut self, function: u32) -> Result<JsValue, JsValue> {
        let effects = self.0.effects_of(FunctionId(function))?;
        Ok(serde_wasm_bindgen::to_value(&effects.purity())?)
    }

    #[wasm_bindgen(js_name = effectsOf)]
    pub fn effects_of(&mut self, function: u32) -> Result<JsValue, JsValue> {
        let effects = self.0.effects_of(FunctionId(function))?;
        Ok(serde_wasm_bindgen::to_value(
            &effects.iter().collect::<Vec<_>>(),
        )?)
    }

    pub fn explain(&mut self, function: u32, effect: JsValue) -> Result<Vec<u32>, JsValue> {
        let effect = serde_wasm_bindgen::from_value(effect)?;
        let path = self.0.explain(FunctionId(function), &effect)?;
        Ok(path.into_iter().map(|FunctionId(id)| id).collect())
    }

    #[wasm_bindgen(getter, js_name = analyzedCount)]
    pub fn analyzed_count(&self) -> usize {
        self.0.analyzed_count()
    }
}
