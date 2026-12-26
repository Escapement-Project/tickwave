//! Metered modules run natively, by Wasmtime.

use crate::{Error, FUEL, FUEL_GLOBAL};
use escapement_tickwave_decode::external::{Fault, Instance, Module, Op};
use std::sync::LazyLock;
use wasmtime::{Config, Engine, Global, InstancePre, Linker, Memory, Store, TypedFunc, Val};

static ENGINE: LazyLock<Engine> = LazyLock::new(|| {
    let mut config = Config::new();
    // The same answer on every machine.
    config.cranelift_nan_canonicalization(true);
    Engine::new(&config).expect("a fixed configuration")
});

/// A metered module compiled.
pub struct Compiled {
    module: InstancePre<()>,
}

impl Compiled {
    /// Compiles what [`meter`](crate::meter) gave.
    pub fn new(metered: &[u8]) -> Result<Self, Error> {
        let bad = |e: wasmtime::Error| Error::Compile(format!("{e:#}"));
        let module = wasmtime::Module::from_binary(&ENGINE, metered).map_err(bad)?;
        let module = Linker::new(&ENGINE).instantiate_pre(&module).map_err(bad)?;
        Ok(Self { module })
    }
}

fn failed(e: &wasmtime::Error) -> Fault {
    Fault::Failed(match e.downcast_ref::<wasmtime::Trap>() {
        Some(trap) => trap.to_string(),
        None => format!("{e:#}"),
    })
}

impl Module for Compiled {
    fn instance(&self) -> Result<Box<dyn Instance>, Fault> {
        let mut store = Store::new(&ENGINE, ());
        let instance = self
            .module
            .instantiate(&mut store)
            .map_err(|e| failed(&e))?;
        let lacks = || Fault::Failed("it isn't metered".into());
        let fuel = instance
            .get_global(&mut store, FUEL_GLOBAL)
            .ok_or_else(lacks)?;
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or_else(lacks)?;
        let room = instance.get_typed_func(&mut store, "tickwave_room");
        let call = instance.get_typed_func(&mut store, "tickwave_call");
        Ok(Box::new(Started {
            room: room.map_err(|e| failed(&e))?,
            call: call.map_err(|e| failed(&e))?,
            has: (0, 0),
            memory,
            fuel,
            store,
        }))
    }
}

struct Started {
    store: Store<()>,
    memory: Memory,
    fuel: Global,
    room: TypedFunc<u32, u32>,
    call: TypedFunc<(u32, u32), u64>,
    /// The room it has given, and how large that is.
    has: (u32, usize),
}

impl Started {
    fn fault(&mut self, e: &wasmtime::Error) -> Fault {
        match self.fuel.get(&mut self.store).i64() {
            Some(..0) => Fault::TooLong,
            _ => failed(e),
        }
    }
}

impl Instance for Started {
    fn call(&mut self, op: Op, input: &[u8], answer: &mut dyn FnMut(&[u8])) -> Result<(), Fault> {
        let outside = || Fault::Failed("it gave a place outside its memory".into());
        let full = self.fuel.set(&mut self.store, Val::I64(FUEL));
        full.map_err(|e| failed(&e))?;
        let len = u32::try_from(input.len()).map_err(|_| outside())?;
        if self.has.1 < input.len() {
            let at = self.room.call(&mut self.store, len);
            self.has = (at.map_err(|e| self.fault(&e))?, input.len());
        }
        let to = self
            .memory
            .data_mut(&mut self.store)
            .get_mut(self.has.0 as usize..);
        let to = to
            .and_then(|m| m.get_mut(..input.len()))
            .ok_or_else(outside)?;
        to.copy_from_slice(input);
        let gave = self.call.call(&mut self.store, (op as u32, len));
        let gave = gave.map_err(|e| self.fault(&e))?;
        let (at, n) = (gave as u32 as usize, (gave >> 32) as usize);
        let from = self.memory.data(&self.store).get(at..);
        answer(from.and_then(|m| m.get(..n)).ok_or_else(outside)?);
        Ok(())
    }
}
