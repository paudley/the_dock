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

/// The Lua version this runtime implements, as (major, minor).
const LUA_VERSION: (u32, u32) = (5, 4);
/// `string` functions that run a pattern matcher in C. The instruction hook cannot
/// interrupt one, so a pathological pattern would run without bound.
const PATTERN_FUNCTIONS: [&str; 4] = ["find", "match", "gmatch", "gsub"];

/// Whether this runtime satisfies a block's `databook:runtime`, which must be `lua>=MAJOR.MINOR`
/// with a version no newer than the one embedded here.
pub fn satisfies(runtime: &str) -> bool {
    let Some((major, minor)) = runtime
        .strip_prefix("lua>=")
        .and_then(|version| version.split_once('.'))
    else {
        return false;
    };
    match (major.parse::<u32>(), minor.parse::<u32>()) {
        (Ok(major), Ok(minor)) => (major, minor) <= LUA_VERSION,
        _ => false,
    }
}

/// Load `code` as text with only `string` in scope, call the function it returns with
/// `arguments`, and return the integers that function returns.
///
/// The environment holds `string` and nothing else, so the block has no `os`, `io`,
/// `package`, `debug`, `load` or `require`. The pattern-matching functions `find`, `match`,
/// `gmatch` and `gsub` are removed from `string`, which is also the string metatable's
/// `__index`, so no spelling reaches them. Every call gets a fresh interpreter.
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
    let string: mlua::Table = lua
        .globals()
        .get("string")
        .map_err(|e| LuaError::Start(e.to_string()))?;
    for name in PATTERN_FUNCTIONS {
        string
            .raw_set(name, mlua::Value::Nil)
            .map_err(|e| LuaError::Start(e.to_string()))?;
    }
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
            assert!(message.contains("nil value"), "{global}: {message}");
        }
    }

    #[test]
    fn pattern_matching_is_refused_by_name_and_returns_at_once() {
        let backtracking = "local s = string.rep('a', 20000) .. 'b' ";
        for (call, name) in [
            ("string.find(s, '(a*)*$c')", "find"),
            ("s:match('(a*)*$c')", "match"),
            ("s:gmatch('(a*)*$c')", "gmatch"),
            ("string.gsub(s, '(a*)*$c', '')", "gsub"),
        ] {
            let started = std::time::Instant::now();
            let message = failure(&format!(
                "{backtracking} local _ = {call} return 1, 1, 1, 1"
            ));
            assert!(
                message.contains("nil value") && message.contains(name),
                "{name}: {message}"
            );
            assert!(
                started.elapsed().as_secs() < 5,
                "{name} was not refused promptly"
            );
        }
    }

    #[test]
    fn other_string_functions_remain() {
        let code = "return function(low, high) return #string.rep('x', 3), string.len('ab'), ('abc'):byte(1), 1 end";
        assert_eq!(run(code, (0, 0)).expect("runs"), (3, 2, 97, 1));
    }

    #[test]
    fn runtime_constraint_must_be_lua_no_newer_than_the_embedded_version() {
        assert!(satisfies("lua>=5.4") && satisfies("lua>=5.1"));
        for refused in [
            "luajit>=2.1",
            "lua>=5.5",
            "lua>=6.0",
            "lua",
            "lua>=five.four",
            "",
        ] {
            assert!(!satisfies(refused), "{refused}");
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
