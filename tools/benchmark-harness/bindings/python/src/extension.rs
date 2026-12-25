//! The handler bridge of the Python binding, for the benches in `packages/python/benches`.

use binding_conversion::{CASES, Case, Conversion as Measured, Error, Options, Pair};
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use pyo3_async_runtimes::tokio::get_runtime;
use spikard_py_bridge::service::PyHandlerBridge;
use std::path::PathBuf;
use std::sync::Arc;

fn to_py(error: Error) -> PyErr {
    PyRuntimeError::new_err(error.to_string())
}

fn bridge(handler: &Bound<'_, PyAny>) -> PyResult<Arc<dyn spikard::Handler>> {
    Ok(Arc::new(PyHandlerBridge::new(handler.py(), handler)?))
}

/// One case, checked. A call blocks until the response is back.
#[pyclass(frozen)]
struct Conversion {
    pair: Pair,
}

impl Conversion {
    fn call(py: Python<'_>, conversion: &Measured) -> PyResult<()> {
        py.detach(|| get_runtime().block_on(conversion.call())).map_err(to_py)
    }
}

#[pymethods]
impl Conversion {
    #[new]
    fn new(py: Python<'_>, case: &str, handler: &Bound<'_, PyAny>) -> PyResult<Self> {
        let case: Case = case.parse().map_err(to_py)?;
        let bridge = bridge(handler)?;
        let pair = py
            .detach(|| get_runtime().block_on(Pair::prepare(case, bridge)))
            .map_err(to_py)?;
        Ok(Self { pair })
    }

    /// Calls the Python handler through the bridge.
    fn bridge(&self, py: Python<'_>) -> PyResult<()> {
        Self::call(py, &self.pair.bridge)
    }

    /// Calls the same handler written in Rust.
    fn direct(&self, py: Python<'_>) -> PyResult<()> {
        Self::call(py, &self.pair.direct)
    }
}

/// The names of the cases.
#[pyfunction]
fn cases() -> Vec<String> {
    CASES.iter().map(ToString::to_string).collect()
}

/// Runs the criterion benchmarks and returns the ids of those that ran.
#[pyfunction]
fn run(py: Python<'_>, handler: &Bound<'_, PyAny>, output: PathBuf, smoke: bool) -> PyResult<Vec<String>> {
    let bridge = bridge(handler)?;
    let options = Options { smoke, output };
    py.detach(|| binding_conversion::run("python", &bridge, get_runtime().handle(), &options))
        .map_err(to_py)
}

#[pymodule]
fn spikard_bench_python(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<Conversion>()?;
    module.add_function(wrap_pyfunction!(cases, module)?)?;
    module.add_function(wrap_pyfunction!(run, module)?)?;
    Ok(())
}
