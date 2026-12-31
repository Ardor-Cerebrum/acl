//! Browser bindings for the same checked session used by native clients.
use crate::{Diagnostic, Overrides, mechanics::AssemblySession};
use serde::{Serialize, de::DeserializeOwned};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct Assembly(AssemblySession);

#[wasm_bindgen]
impl Assembly {
    #[wasm_bindgen(constructor)]
    pub fn new(entry: &str, files: &str) -> Result<Assembly, JsValue> {
        AssemblySession::from_sources(entry, decode(files)?, &Overrides::new(), None)
            .map(Self)
            .map_err(error)
    }

    pub fn scene(&self) -> Result<String, JsValue> {
        self.frame(self.0.scene().map_err(error)?)
    }

    pub fn state(&self) -> Result<String, JsValue> {
        encode(self.0.state())
    }

    pub fn set_joints(&mut self, values: &str) -> Result<String, JsValue> {
        let values = decode(values)?;
        self.update(|session| session.set_joints(&values).map(|_| ()))
    }

    pub fn set_pose(&mut self, pose: Option<String>) -> Result<String, JsValue> {
        self.update(|session| session.set_pose(pose.as_deref()).map(|_| ()))
    }
}

impl Assembly {
    fn update(
        &mut self,
        edit: impl FnOnce(&mut AssemblySession) -> Result<(), Diagnostic>,
    ) -> Result<String, JsValue> {
        let previous = self.0.scene().map_err(error)?;
        edit(&mut self.0).map_err(error)?;
        let current = self.0.scene().map_err(error)?;
        self.frame(current.changes_since(&previous).map_err(error)?)
    }

    fn frame(&self, scene: impl Serialize) -> Result<String, JsValue> {
        #[derive(Serialize)]
        struct Frame<T> {
            size_mm: [f64; 3],
            volume_mm3: f64,
            solids: usize,
            #[serde(flatten)]
            scene: T,
        }
        let state = self.0.state();
        encode(&Frame {
            size_mm: state.size_mm,
            volume_mm3: state.volume_mm3,
            solids: state.solids,
            scene,
        })
    }
}

fn encode(value: &impl Serialize) -> Result<String, JsValue> {
    serde_json::to_string(value).map_err(|e| error(Diagnostic::new(e)))
}

fn decode<T: DeserializeOwned>(text: &str) -> Result<T, JsValue> {
    serde_json::from_str(text).map_err(|e| error(Diagnostic::new(e)))
}

fn error(diagnostic: Diagnostic) -> JsValue {
    JsValue::from_str(&serde_json::json!(diagnostic).to_string())
}
