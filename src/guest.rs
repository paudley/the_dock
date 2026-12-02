use crate::model::*;
use anyhow::{Context, Result, ensure};
use std::collections::HashMap;
use wasmtime::{Config, Engine, Instance, Module, Store};

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#integer";

pub struct Guests {
    engine: Engine,
    modules: HashMap<String, Module>,
}
impl Guests {
    pub fn new() -> Result<Self> {
        let mut config = Config::new();
        config.consume_fuel(true);
        Ok(Self {
            engine: Engine::new(&config)?,
            modules: HashMap::new(),
        })
    }
    pub fn exports(&self, bytes: &[u8]) -> Result<Vec<String>> {
        let m = Module::new(&self.engine, bytes)?;
        ensure!(
            m.imports().next().is_none(),
            "guest imports exceed dock profile"
        );
        let mut store = Store::new(&self.engine, ());
        store.set_fuel(100_000)?;
        let instance = Instance::new(&mut store, &m, &[])?;
        let mut result = Vec::new();
        for e in m.exports() {
            instance.get_typed_func::<(i64, i64, i64, i64), i32>(&mut store, e.name())?;
            result.push(name(e.name())?.to_owned());
        }
        ensure!(!result.is_empty(), "guest exports no operations");
        Ok(result)
    }
    pub fn call(&mut self, h: &Holon, op: &str, input: [i64; 4]) -> Result<i32> {
        ensure!(
            h.release.operations.iter().any(|s| s == op),
            "{} has no operation {op}",
            h.asset().id
        );
        let prefix = format!(
            "<urn:dock:call> <{RDF_TYPE}> <urn:dock:Invocation> .\n<urn:dock:call> <urn:dock:operation> <urn:dock:{op}> .\n<urn:dock:call> <urn:dock:subject> <urn:dock:{}> .\n",
            h.asset().id
        );
        let mut data = prefix;
        for (i, value) in input.iter().enumerate() {
            data.push_str(&format!(
                "<urn:dock:call> <urn:dock:argument{}> \"{value}\"^^<{XSD}> .\n",
                i + 1
            ));
        }
        validate(&data, &h.shapes)?;
        if !self.modules.contains_key(&h.release.wasm) {
            self.modules
                .insert(h.release.wasm.clone(), Module::new(&self.engine, &h.wasm)?);
        }
        let module = self.modules.get(&h.release.wasm).context("module cache")?;
        let mut store = Store::new(&self.engine, ());
        store.set_fuel(100_000)?;
        let instance = Instance::new(&mut store, module, &[])?;
        let function = instance.get_typed_func::<(i64, i64, i64, i64), i32>(&mut store, op)?;
        let [a, b, c, d] = input;
        let result = function.call(&mut store, (a, b, c, d))?;
        let out = format!(
            "<urn:dock:answer> <{RDF_TYPE}> <urn:dock:Assessment> .\n<urn:dock:answer> <urn:dock:decision> \"{result}\"^^<{XSD}> ."
        );
        validate(&out, &h.shapes)?;
        Ok(result)
    }
}
pub fn validate(data: &str, shapes: &str) -> Result<()> {
    let r = purrdf_shapes::engine::validate_graphs(data, shapes, None)?;
    ensure!(
        r.conforms,
        "embedded SHACL contract refused invocation: {:?}",
        r.results
    );
    Ok(())
}
