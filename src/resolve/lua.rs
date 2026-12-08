//! Runs a catalog Lua block with no ambient authority and bounded work.

use mlua::chunk::ChunkMode;
use mlua::{HookTriggers, Lua, LuaOptions, StdLib, VmState};
use std::cell::Cell;
use thiserror::Error;

/// VM instructions a block may execute in one call.
const INSTRUCTION_LIMIT: u32 = 1_000_000;
/// The hook runs after this many instructions, so the limit is a multiple of it.
const HOOK_INTERVAL: u32 = 1_000;
/// Bytes a block may allocate beyond the bare interpreter.
const MEMORY_LIMIT: usize = 1 << 20;

/// A block that did not produce integers within its limits.
#[derive(Debug, Error)]
pub enum LuaError {
    #[error("the Lua runtime could not start: {0}")]
    Start(String),
    #[error(
        "the Lua block failed or exceeded its limits ({INSTRUCTION_LIMIT} instructions, {MEMORY_LIMIT} bytes): {0}"
    )]
    Run(String),
}

/// Load `code` as text with only `string` in scope, call the function it returns with
/// `arguments`, and return the integers that function returns.
///
/// The environment holds `string` and nothing else, so the block has no `os`, `io`,
/// `package`, `debug`, `load` or `require`. Every call gets a fresh interpreter.
pub fn run(code: &str, arguments: (i64, i64)) -> Result<(i64, i64, i64, i64), LuaError> {
    let lua = Lua::new_with(StdLib::STRING, LuaOptions::new())
        .map_err(|e| LuaError::Start(e.to_string()))?;
    lua.set_memory_limit(lua.used_memory() + MEMORY_LIMIT)
        .map_err(|e| LuaError::Start(e.to_string()))?;
    let executed = Cell::new(0u32);
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(HOOK_INTERVAL),
        move |_, _| {
            executed.set(executed.get() + HOOK_INTERVAL);
            if executed.get() > INSTRUCTION_LIMIT {
                Err(mlua::Error::runtime("instruction limit reached"))
            } else {
                Ok(VmState::Continue)
            }
        },
    )
    .map_err(|e| LuaError::Start(e.to_string()))?;
    let environment = lua
        .create_table()
        .map_err(|e| LuaError::Start(e.to_string()))?;
    let string: mlua::Value = lua
        .globals()
        .get("string")
        .map_err(|e| LuaError::Start(e.to_string()))?;
    environment
        .set("string", string)
        .map_err(|e| LuaError::Start(e.to_string()))?;
    let function: mlua::Function = lua
        .load(code)
        .set_name("convert")
        .set_mode(ChunkMode::Text)
        .set_environment(environment)
        .eval()
        .map_err(|e| LuaError::Run(e.to_string()))?;
    function
        .call(arguments)
        .map_err(|e| LuaError::Run(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(body: &str) -> String {
        let code = format!("return function(low, high) {body} end");
        run(&code, (32, 41))
            .expect_err("the block must be refused")
            .to_string()
    }

    #[test]
    fn exact_integers_come_back_untouched() {
        let code = "return function(low, high) return low, 1, high, 2 end";
        assert_eq!(run(code, (32, 41)).expect("runs"), (32, 1, 41, 2));
    }

    #[test]
    fn block_has_no_file_os_package_debug_or_loader_access() {
        for global in [
            "io", "os", "package", "debug", "require", "load", "dofile", "_G",
        ] {
            let message = failure(&format!("return {global}.x, 1, 1, 1"));
            assert!(
                message.contains("nil value") || message.contains("attempt to"),
                "{global}: {message}"
            );
        }
    }

    #[test]
    fn runaway_loop_stops_at_the_instruction_limit() {
        assert!(failure("while true do end").contains("instruction limit"));
    }

    #[test]
    fn allocation_stops_at_the_memory_limit() {
        let message = failure("local s = 'x' for i = 1, 40 do s = s .. s end return #s, 1, 1, 1");
        assert!(message.contains("memory"), "{message}");
    }
}
