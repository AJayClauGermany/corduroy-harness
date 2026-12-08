//! The probe: the fixed add-on `corduroy-conformance`'s check of an add-on host drives,
//! written for the reference add-on host. For the tests only; it ships in no agent.
//!
//! It imports `fs-read` and nothing else, and offers one tool, `read`, which reads the file
//! its input names (`{"path": "..."}`) and answers with its text. A refusal comes back as
//! the tool's error. An add-on host that is not WebAssembly has a probe of its own form
//! that does the same.

use corduroy_guest::host::fs_read;
use corduroy_guest::{AddOn, AddOnInfo, ToolError, ToolSpec};
use serde_json::Value;

struct Probe;

impl AddOn for Probe {
    fn activate(_config: String) -> Result<AddOnInfo, String> {
        Ok(
            AddOnInfo::new("probe", env!("CARGO_PKG_VERSION")).tool(ToolSpec::new(
                "read",
                "The text of the file at `path`.",
                r#"{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}"#,
            )),
        )
    }

    fn call_tool(name: String, input: String) -> Result<String, ToolError> {
        if name != "read" {
            return Err(ToolError::UnknownTool(name));
        }
        let input: Value = serde_json::from_str(&input)
            .map_err(|error| ToolError::InvalidInput(error.to_string()))?;
        let path = input
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::InvalidInput("`path` is required".to_owned()))?;
        Ok(fs_read::read(path)?)
    }
}

corduroy_guest::export!(Probe);
