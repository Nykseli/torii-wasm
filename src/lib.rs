use pyo3::prelude::*;
use wasmtime::{
    Caller, Config, Engine, Func, Instance, Memory, MemoryTypeBuilder, Module, Store, TypedFunc,
};

#[pyclass]
struct WasmInstance {
    memory: Memory,
    store: Store<()>,
}

#[pymethods]
impl WasmInstance {
    #[new]
    fn new() -> Self {
        let mut config = Config::new();
        config.strategy(wasmtime::Strategy::Winch);
        let engine = Engine::new(&config).unwrap();
        let mut store = Store::new(&engine, ());

        let mem_type = MemoryTypeBuilder::new()
            .memory64(true)
            .shared(true)
            .min(2)
            .max(Some(2))
            .build()
            .unwrap();
        let memory = Memory::new(&mut store, mem_type).unwrap();
        Self { memory, store }
    }
}

#[pyclass]
struct WasmValue {
    /// Pointer to the wasm value, unsafely as usize as *mut u8 makes pyo3 unhappy
    ptr: usize,
    /// Value length in bits
    length: u64,
}

#[pymethods]
impl WasmValue {
    #[new]
    fn new(instance: &WasmInstance, length: u64, offset: usize, value: u64) -> Self {
        let ptr = unsafe { instance.memory.data_ptr(&instance.store).add(offset * 8) as usize };
        let new = Self { ptr, length };
        new.set(value);
        new
    }

    fn set(&self, value: u64) {
        // make sure the value is always fits the bits
        let value = value & ((1 << self.length) - 1);
        // TODO: fix for big as wasm values are always little endian
        unsafe { *(self.ptr as *mut u64) = value };
    }

    fn get(&self) -> u64 {
        // TODO: fix for big endian as value here is always little endian
        unsafe { *(self.ptr as *mut u64) }
    }
}

#[pyclass]
struct WasmRunner {
    /// wasm function that gets extracted from the compiled module
    runner: TypedFunc<(), u64>,
    instance: Py<WasmInstance>,
}

#[pymethods]
impl WasmRunner {
    #[new]
    fn new(src: &str, instance: Py<WasmInstance>, callback: Py<PyAny>) -> Self {
        let runner = Python::attach(|py| {
            let mut wasm = instance.try_borrow_mut(py).unwrap();
            let module = Module::new(wasm.store.engine(), src).unwrap();

            let py_callback = Func::wrap(
                &mut wasm.store,
                move |_: Caller<'_, ()>, index: u64, value: u64| {
                    Python::attach(|py| {
                        callback.call1(py, (index, value)).unwrap();
                    });
                },
            );

            let imports = [wasm.memory.into(), py_callback.into()];
            let inst = Instance::new(&mut wasm.store, &module, &imports).unwrap();
            inst.get_typed_func(&mut wasm.store, "run").unwrap()
        });

        Self { runner, instance }
    }

    fn __call__(&mut self) -> u64 {
        Python::attach(|py| {
            let mut wasm = self.instance.try_borrow_mut(py).unwrap();
            self.runner.call(&mut wasm.store, ()).unwrap()
        })
    }
}

/// A Python module implemented in Rust.
#[pymodule]
fn torii_wasm(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<WasmInstance>()?;
    m.add_class::<WasmValue>()?;
    m.add_class::<WasmRunner>()?;
    Ok(())
}
