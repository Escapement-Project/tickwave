//! Decoders from WASM modules, run by the browser beside this module. The worker holds their
//! instances (`web/src/decode/external.ts`), each by its number, and copies what goes in and what
//! comes back, as neither module sees the other's memory.

use escapement_tickwave_decode::external::{Fault, Instance, Module, Op};
use escapement_tickwave_decode::recipe::Registry;
use escapement_tickwave_external::{Error, FUEL, FUEL_GLOBAL, add_through};
use js_sys::Uint8Array;
use std::sync::Arc;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    /// Compiles a module whose spending `global` counts down from `fuel`, and gives its number.
    #[wasm_bindgen(catch, js_namespace = globalThis, js_name = tickwaveExternalCompile)]
    fn compile(metered: &[u8], global: &str, fuel: i64) -> Result<u32, JsValue>;
    /// The number of a new instance of module `module`.
    #[wasm_bindgen(catch, js_namespace = globalThis, js_name = tickwaveExternalStart)]
    fn start(module: u32) -> Result<u32, JsValue>;
    /// A view of what the instance answers to call `op` of `input`, until its next call. None where
    /// it spent what a call may.
    #[wasm_bindgen(catch, js_namespace = globalThis, js_name = tickwaveExternalCall)]
    fn call(instance: u32, op: u32, input: &[u8]) -> Result<Option<Uint8Array>, JsValue>;
    #[wasm_bindgen(js_namespace = globalThis, js_name = tickwaveExternalEnd)]
    fn end(instance: u32);
    /// Lets module `module` go. Its instances stay.
    #[wasm_bindgen(js_namespace = globalThis, js_name = tickwaveExternalForget)]
    fn forget(module: u32);
    /// Tells the page's console what a decoder that failed said last.
    #[wasm_bindgen(js_namespace = console)]
    fn warn(words: &str);
}

fn words(e: JsValue) -> String {
    js_sys::Error::from(e).message().into()
}

/// Adds the decoders of the module `bytes` hold to `registry`, or none of them.
pub fn add(registry: &mut Registry, bytes: &[u8]) -> Result<(), Error> {
    let hear = |decoder: &str, words: &str| warn(&format!("tickwave: {decoder} failed: {words}"));
    add_through(registry, bytes, Arc::new(hear), |metered| {
        let module = compile(metered, FUEL_GLOBAL, FUEL).map_err(|e| Error::Compile(words(e)))?;
        Ok(Arc::new(Compiled(module)))
    })
}

struct Compiled(u32);

impl Module for Compiled {
    fn instance(&self) -> Result<Box<dyn Instance>, Fault> {
        let number = start(self.0).map_err(|e| Fault::Failed(words(e)))?;
        Ok(Box::new(Started {
            number,
            answer: vec![],
        }))
    }
}

impl Drop for Compiled {
    fn drop(&mut self) {
        forget(self.0);
    }
}

struct Started {
    number: u32,
    /// The last answer, its room kept for the next.
    answer: Vec<u8>,
}

impl Instance for Started {
    fn call(&mut self, op: Op, input: &[u8], answer: &mut dyn FnMut(&[u8])) -> Result<(), Fault> {
        match call(self.number, op as u32, input) {
            Ok(Some(gave)) => {
                self.answer.resize(gave.length() as usize, 0);
                gave.copy_to(&mut self.answer);
                answer(&self.answer);
                Ok(())
            }
            Ok(None) => Err(Fault::TooLong),
            Err(e) => Err(Fault::Failed(words(e))),
        }
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        end(self.number);
    }
}
