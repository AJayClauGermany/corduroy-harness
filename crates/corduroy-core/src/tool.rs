//! Tools: the things a model can ask the harness to do.
//!
//! The harness has no tools of its own. Plugins register them in the [`Tools`] registry,
//! which the host provides under the name [`TOOLS`].
//!
//! A tool is described by a [`ToolSpec`] and returns a [`ToolOutput`]: a list of [`Content`]
//! blocks, text or images. Both can grow without breaking the code that builds them, so a
//! spec is made with [`ToolSpec::new`] and an output from text or from blocks:
//!
//! ```
//! use corduroy_core::{Content, Tool, ToolError, ToolOutput, ToolSpec, tool_fn};
//!
//! let spec = ToolSpec::new("shout", "Upper-cases its input.", r#"{"type":"object"}"#)
//!     .read_only(true)
//!     .replay_safe(true);
//! // A closure may return text, or anything else that is a `ToolOutput`.
//! let shout = tool_fn(spec, |input| Ok(input.to_uppercase()));
//! assert_eq!(shout.call("hi")?.to_text(), "HI");
//!
//! let chart = ToolOutput::new(vec![
//!     Content::text("the chart"),
//!     Content::image("image/png", vec![0x89, b'P', b'N', b'G']),
//! ]);
//! assert_eq!(chart.to_text(), "the chart\n[image: image/png, 4 bytes]");
//! # Ok::<(), ToolError>(())
//! ```

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;
use core::error::Error;
use core::fmt;

use crate::registry::Registry;

/// Name under which the host provides the [`Tools`] registry.
pub const TOOLS: &str = "tools";

/// The registry of every tool currently available to the model.
pub type Tools = Registry<dyn Tool>;

/// How a tool presents itself to the model.
///
/// More may be said about a tool in later versions, so a spec is built with
/// [`new`](Self::new) and the methods that follow it, never as a literal.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ToolSpec {
    /// Unique name the model uses to call the tool.
    pub name: String,
    /// What the tool does and when to use it.
    pub description: String,
    /// JSON Schema for the tool's input object, as JSON text.
    pub input_schema: String,
    /// Whether a call may simply be made again when nobody knows if it already ran.
    ///
    /// A run that is picked up after a crash finds calls it asked for and has no result for.
    /// Such a call is repeated only if its tool says here that doing it twice is the same as
    /// doing it once (a read, a write of fixed contents). Otherwise the model is told the
    /// call was interrupted and decides for itself.
    pub replay_safe: bool,
    /// Whether the tool only looks and never changes anything. Gates see this, so an
    /// approval policy can let reads through and ask about writes.
    pub read_only: bool,
    /// How much of the model's context one result should take at most, and which part of a
    /// longer one is kept. `None` leaves it to whoever runs the call. See [`ResultBudget`].
    pub result: Option<ResultBudget>,
}

/// Which part of a tool's result is kept when it is too long for the model.
///
/// More ways may follow, so code that reads one needs an arm for the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Keep {
    /// The start: right for a file read from its top, or a list in order of interest.
    Head,
    /// The end: right for the output of a command, where the error comes last.
    Tail,
    /// The start and the end, with the middle left out. What is assumed of a tool that
    /// does not say.
    #[default]
    Ends,
}

impl Keep {
    /// The word for this in a tool's own description of itself (`result-keep` in the
    /// add-on world): `head`, `tail` or `ends`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Head => "head",
            Self::Tail => "tail",
            Self::Ends => "ends",
        }
    }

    /// The way `word` names, if it names one.
    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "head" => Some(Self::Head),
            "tail" => Some(Self::Tail),
            "ends" => Some(Self::Ends),
            _ => None,
        }
    }
}

/// What a tool says about the size of its results: the most one should take of the model's
/// context, and which part of a longer one is kept.
///
/// The size is in tokens, since that is what a model's context is counted in, and a token
/// is taken to be [`BYTES_PER_TOKEN`] bytes of text: nobody but the model's own tokenizer
/// knows the real count, and the same bytes come to very different counts (prose near four
/// bytes to a token, a server's log nearer one and a half). Whoever runs the call cuts a
/// longer result, and may hold a call to less than its tool asked for when the model holds
/// little. A tool that would rather choose what to leave out asks what its call may return
/// ([`call::budget`](crate::call::budget)) and keeps to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ResultBudget {
    /// The most one result should take, in tokens of [`BYTES_PER_TOKEN`] bytes.
    pub tokens: u32,
    /// Which part of a longer result is kept.
    pub keep: Keep,
}

/// How many bytes of text are counted as one token wherever a size is estimated.
pub const BYTES_PER_TOKEN: u32 = 3;

impl ResultBudget {
    /// At most `tokens` tokens of a result, keeping `keep` of a longer one.
    #[must_use]
    pub const fn new(tokens: u32, keep: Keep) -> Self {
        Self { tokens, keep }
    }

    /// The budget in bytes of text.
    #[must_use]
    pub const fn bytes(self) -> usize {
        (self.tokens as usize).saturating_mul(BYTES_PER_TOKEN as usize)
    }
}

impl ToolSpec {
    /// A tool called `name`, with what it does and the JSON Schema of its input object as
    /// JSON text. It is neither [replay-safe](Self::replay_safe()) nor
    /// [read-only](Self::read_only()) until said so.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        input_schema: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            input_schema: input_schema.into(),
            replay_safe: false,
            read_only: false,
            result: None,
        }
    }

    /// Say how much of the model's context one result should take at most, in tokens, and
    /// which part of a longer one is kept. See [`ResultBudget`].
    #[must_use]
    pub const fn result(mut self, tokens: u32, keep: Keep) -> Self {
        self.result = Some(ResultBudget::new(tokens, keep));
        self
    }

    /// Say whether calling the tool twice is the same as calling it once, so that a call
    /// nobody knows the fate of may simply be made again. See the field of the same name.
    #[must_use]
    pub const fn replay_safe(mut self, replay_safe: bool) -> Self {
        self.replay_safe = replay_safe;
        self
    }

    /// Say whether the tool only looks and never changes anything. See the field of the
    /// same name.
    #[must_use]
    pub const fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }
}

/// One block of a tool's result.
///
/// More kinds may follow, so code that takes blocks apart needs an arm for the rest. A
/// block's [`Display`](fmt::Display) form is the text that stands for it wherever only text
/// can go: text as it is, an image as a marker saying what it is and how large, such as
/// `[image: image/png, 1234 bytes]`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Content {
    /// Text for the model to read.
    Text(String),
    /// An image for the model to look at.
    Image {
        /// What kind of image `data` is, such as `image/png`.
        mime_type: String,
        /// The image itself: its bytes as they would be in a file, not encoded as text.
        data: Vec<u8>,
    },
}

impl Content {
    /// A block of text.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text(text.into())
    }

    /// An image of the kind `mime_type` names, such as `image/png`, from its bytes.
    #[must_use]
    pub fn image(mime_type: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
        Self::Image {
            mime_type: mime_type.into(),
            data: data.into(),
        }
    }
}

impl fmt::Display for Content {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => f.write_str(text),
            Self::Image { mime_type, data } => {
                write!(f, "[image: {mime_type}, {} bytes]", data.len())
            }
        }
    }
}

/// What a tool says its result came to, apart from the result itself.
///
/// The call succeeded (the tool ran and returned), and this says how the work it did went,
/// for a reader that knows the tool. A shell's command that exited 1 is a call that
/// succeeded with a `code` of 1.
///
/// The model is not shown it: it reads the result's text, which says the same in its own words.
/// The `tool/result` event records it as `"returned"`.
///
/// Every part is optional. `code` is the tool's own (an exit status, an HTTP status), and
/// `success` is for a tool that knows what its result means: a shell does not know that
/// `grep` exiting 1 means only that nothing matched, so it gives the code alone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Returned {
    /// The tool's own code for how the work went, such as an exit status.
    pub code: Option<i64>,
    /// Whether the work succeeded, where the tool can tell.
    pub success: Option<bool>,
}

impl Returned {
    /// A report that says nothing yet.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            code: None,
            success: None,
        }
    }

    /// The same, with the tool's own `code`.
    #[must_use]
    pub const fn with_code(mut self, code: i64) -> Self {
        self.code = Some(code);
        self
    }

    /// The same, saying whether the work succeeded.
    #[must_use]
    pub const fn with_success(mut self, success: bool) -> Self {
        self.success = Some(success);
        self
    }

    /// Whether it says nothing.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.code.is_none() && self.success.is_none()
    }

    /// How a payload holds it, as JSON text: `{"code", "success"}`, each where it was said.
    #[must_use]
    pub fn to_json(self) -> String {
        let mut fields = Vec::new();
        if let Some(code) = self.code {
            fields.push(format!("\"code\":{code}"));
        }
        if let Some(success) = self.success {
            fields.push(format!("\"success\":{success}"));
        }
        format!("{{{}}}", fields.join(","))
    }
}

/// Why a tool call failed, as a word a reader can tell apart without reading the text: the
/// call level, beside [`Returned`], the result level. The `tool/result` of a failed call
/// records it as `"error"`.
///
/// The list is closed: only the core adds a word to it. The first four are a [`ToolError`]'s;
/// the rest the harness says of a call it ran or did not. A reader takes a word it does not
/// know as [`Failed`](Self::Failed), so a log a later version wrote still reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Failure {
    /// No tool is registered under the name the model asked for.
    UnknownTool,
    /// The tool rejected its input.
    InvalidInput,
    /// The tool, or what it waited for, could not complete.
    Failed,
    /// The add-on behind the tool lacks a capability the call needed.
    Denied,
    /// A gate, or the person, refused the call: it was not run.
    Refused,
    /// The call was not run, and was answered so (a stop came before it).
    NotRun,
    /// The call was running when its process ended, and is not safe to make again.
    Interrupted,
    /// The harness stopped waiting for the tool, which ran past its time.
    TimedOut,
    /// The call waited for a signal that will not come.
    Lost,
}

impl Failure {
    /// How the log writes it: `unknown-tool`, `invalid-input`, `failed`, `denied`,
    /// `refused`, `not-run`, `interrupted`, `timed-out` or `lost`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnknownTool => "unknown-tool",
            Self::InvalidInput => "invalid-input",
            Self::Failed => "failed",
            Self::Denied => "denied",
            Self::Refused => "refused",
            Self::NotRun => "not-run",
            Self::Interrupted => "interrupted",
            Self::TimedOut => "timed-out",
            Self::Lost => "lost",
        }
    }

    /// The failure `word` names, as [`as_str`](Self::as_str) writes it; a word this version
    /// does not know is [`Failed`](Self::Failed).
    #[must_use]
    pub fn parse(word: &str) -> Self {
        [
            Self::UnknownTool,
            Self::InvalidInput,
            Self::Denied,
            Self::Refused,
            Self::NotRun,
            Self::Interrupted,
            Self::TimedOut,
            Self::Lost,
        ]
        .into_iter()
        .find(|failure| failure.as_str() == word)
        .unwrap_or(Self::Failed)
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What a tool returned: [`Content`] blocks, in the order the model should see them, and
/// what the tool says they came to, if it says ([`Returned`]).
///
/// Most tools return text, and text is a result as it is: a `String` or `&str` becomes a
/// result of one text block wherever a `ToolOutput` is wanted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ToolOutput {
    content: Vec<Content>,
    returned: Option<Returned>,
}

impl ToolOutput {
    /// A result made of `content`, in that order.
    #[must_use]
    pub const fn new(content: Vec<Content>) -> Self {
        Self {
            content,
            returned: None,
        }
    }

    /// The same result, with what the tool says it came to; a report that says nothing is
    /// no report.
    #[must_use]
    pub const fn with_returned(mut self, returned: Returned) -> Self {
        self.returned = if returned.is_empty() {
            None
        } else {
            Some(returned)
        };
        self
    }

    /// What the tool says the result came to, if it says.
    #[must_use]
    pub const fn returned(&self) -> Option<&Returned> {
        self.returned.as_ref()
    }

    /// A result that is one block of text.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self::new(vec![Content::text(text)])
    }

    /// The bytes of text in its blocks: what [`result_payload`] says it holds.
    #[must_use]
    pub fn text_bytes(&self) -> usize {
        self.content
            .iter()
            .map(|block| match block {
                Content::Text(text) => text.len(),
                _ => 0,
            })
            .sum()
    }

    /// Its blocks as a payload holds them, as JSON text: `{"type": "text", "text"}` and
    /// `{"type": "image", "mime_type", "data"}`, the image in base64. A kind of block a
    /// payload has no shape for is written as the text that stands for it.
    #[must_use]
    pub fn content_json(&self) -> String {
        use crate::json::{base64, string};
        let blocks: Vec<String> = self
            .content
            .iter()
            .map(|block| match block {
                Content::Image { mime_type, data } => format!(
                    "{{\"type\":\"image\",\"mime_type\":{},\"data\":\"{}\"}}",
                    string(mime_type),
                    base64(data)
                ),
                text => format!(
                    "{{\"type\":\"text\",\"text\":{}}}",
                    string(&text.to_string())
                ),
            })
            .collect();
        format!("[{}]", blocks.join(","))
    }

    /// The blocks of the result, in order.
    #[must_use]
    pub fn content(&self) -> &[Content] {
        &self.content
    }

    /// The blocks of the result, in order, by value.
    #[must_use]
    pub fn into_content(self) -> Vec<Content> {
        self.content
    }

    /// The result as text, for wherever only text can go (a log line, a plugin that reads
    /// text): its blocks joined by newlines, an image standing as a marker such as
    /// `[image: image/png, 1234 bytes]`. The same as its [`Display`](fmt::Display) form.
    #[must_use]
    pub fn to_text(&self) -> String {
        self.to_string()
    }
}

/// The payload of the `tool/result` event of the call `id` to `tool`, as JSON text.
///
/// One shape for every call, whoever records it: the loop, an extension's call through the
/// harness, an add-on host's `tools.call`.
///
/// `{"id", "tool", "ok", "output", "bytes", "tokens"}`: the result's text as `output`, and
/// how large it is as a model reads it (the `bytes` of its text, and the `tokens` those are
/// counted as, at [`BYTES_PER_TOKEN`]). A failed call (`failure` is some) has `"ok": false`
/// and says why as `"error"` ([`Failure::as_str`]); a result its tool said something of
/// has `"returned"` ([`Returned::to_json`]); and a result that is anything but one block of
/// text has its blocks as `"content"` ([`ToolOutput::content_json`]). Whoever records it
/// may add fields of its own (the loop adds `signal`, `budget` and `cut`).
#[must_use]
pub fn result_payload(
    id: &str,
    tool: &str,
    failure: Option<Failure>,
    output: &ToolOutput,
) -> String {
    use crate::json::string;
    let bytes = output.text_bytes();
    let tokens = bytes.div_ceil(BYTES_PER_TOKEN as usize);
    let mut payload = format!(
        "{{\"id\":{},\"tool\":{},\"ok\":{},\"output\":{},\"bytes\":{bytes},\"tokens\":{tokens}",
        string(id),
        string(tool),
        failure.is_none(),
        string(&output.to_text()),
    );
    if let Some(failure) = failure {
        payload.push_str(",\"error\":");
        payload.push_str(&string(failure.as_str()));
    }
    if let Some(returned) = output.returned() {
        payload.push_str(",\"returned\":");
        payload.push_str(&returned.to_json());
    }
    if !matches!(output.content(), [Content::Text(_)]) {
        payload.push_str(",\"content\":");
        payload.push_str(&output.content_json());
    }
    payload.push('}');
    payload
}

impl fmt::Display for ToolOutput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (position, block) in self.content.iter().enumerate() {
            if position > 0 {
                f.write_str("\n")?;
            }
            block.fmt(f)?;
        }
        Ok(())
    }
}

impl From<String> for ToolOutput {
    fn from(text: String) -> Self {
        Self::text(text)
    }
}

impl From<&str> for ToolOutput {
    fn from(text: &str) -> Self {
        Self::text(text)
    }
}

impl From<Content> for ToolOutput {
    fn from(block: Content) -> Self {
        Self::new(vec![block])
    }
}

impl From<Vec<Content>> for ToolOutput {
    fn from(content: Vec<Content>) -> Self {
        Self::new(content)
    }
}

impl FromIterator<Content> for ToolOutput {
    fn from_iter<I: IntoIterator<Item = Content>>(iter: I) -> Self {
        Self::new(iter.into_iter().collect())
    }
}

/// Why a tool call failed. These are shown to the model, not treated as fatal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolError {
    /// No tool is registered under this name.
    UnknownTool(String),
    /// The tool rejected its input.
    InvalidInput(String),
    /// The tool accepted its input but could not complete.
    Failed(String),
    /// The add-on behind the tool lacks a capability the call needed.
    Denied(String),
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTool(name) => write!(f, "unknown tool `{name}`"),
            Self::InvalidInput(reason) => write!(f, "invalid input: {reason}"),
            Self::Failed(reason) => write!(f, "tool failed: {reason}"),
            Self::Denied(reason) => write!(f, "permission denied: {reason}"),
        }
    }
}

impl ToolError {
    /// Its kind, as the `tool/result` of the call records it.
    #[must_use]
    pub const fn failure(&self) -> Failure {
        match self {
            Self::UnknownTool(_) => Failure::UnknownTool,
            Self::InvalidInput(_) => Failure::InvalidInput,
            Self::Failed(_) => Failure::Failed,
            Self::Denied(_) => Failure::Denied,
        }
    }
}

impl Error for ToolError {}

/// Something the model can ask the harness to do.
pub trait Tool: Send + Sync {
    /// How the tool presents itself to the model.
    fn spec(&self) -> ToolSpec;

    /// Run the tool on `input`, a JSON object matching [`ToolSpec::input_schema`].
    ///
    /// # Errors
    ///
    /// Returns a [`ToolError`] if the input is invalid or the tool cannot complete.
    fn call(&self, input: &str) -> Result<ToolOutput, ToolError>;

    /// Run the tool on `input` for `served`: the session, the tool call and the stop it is
    /// served for, handed over rather than read from the thread.
    ///
    /// This is how [`Tools::call`](Registry::call) runs every tool. By default it is
    /// [`call`](Self::call), which reads the same from the thread
    /// ([`call::current`](crate::call::current), [`call::stopping`](crate::call::stopping)),
    /// so a tool implements one or the other. The thread is still served while either runs,
    /// so a tool that [waits](crate::call::wait_for) or calls another works the same both
    /// ways. The place is marked so that a form of call that can be let go where it waits
    /// stays possible after the freeze.
    ///
    /// # Errors
    ///
    /// As [`call`](Self::call).
    fn call_served(
        &self,
        input: &str,
        served: &crate::call::Served,
    ) -> Result<ToolOutput, ToolError> {
        let _: &crate::call::Served = served;
        self.call(input)
    }
}

/// A [`Tool`] built from a spec and a closure. See [`tool_fn`].
pub struct FnTool<F> {
    spec: ToolSpec,
    call: F,
}

impl<F> fmt::Debug for FnTool<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FnTool")
            .field("spec", &self.spec)
            .finish_non_exhaustive()
    }
}

/// Build a [`Tool`] from its spec and the function that runs it.
///
/// The function returns anything that is a [`ToolOutput`]: a `String` or `&str` for a result
/// of text, a [`Content`] block, a list of them, or a `ToolOutput` itself.
pub const fn tool_fn<F, O>(spec: ToolSpec, call: F) -> FnTool<F>
where
    F: Fn(&str) -> Result<O, ToolError> + Send + Sync,
    O: Into<ToolOutput>,
{
    FnTool { spec, call }
}

impl<F, O> Tool for FnTool<F>
where
    F: Fn(&str) -> Result<O, ToolError> + Send + Sync,
    O: Into<ToolOutput>,
{
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn call(&self, input: &str) -> Result<ToolOutput, ToolError> {
        (self.call)(input).map(Into::into)
    }
}

impl Registry<dyn Tool> {
    /// The specs of every registered tool, sorted by name.
    #[must_use]
    pub fn specs(&self) -> Vec<ToolSpec> {
        self.entries().iter().map(|tool| tool.spec()).collect()
    }

    /// Look up `name` and run it with `input`.
    ///
    /// The first tool run for a tool call the thread serves is that call: it can
    /// [wait](crate::call::wait_for). One run while that tool is still running, a tool
    /// calling another, is a call made inside it ([`call::nested`](crate::call::nested)),
    /// and cannot make the outer call wait. Nothing asks the gates or records the call:
    /// that is the harness's, for the calls it makes.
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::UnknownTool`] if `name` is not registered, or whatever error the
    /// tool itself returns.
    pub fn call(&self, name: &str, input: &str) -> Result<ToolOutput, ToolError> {
        // The registry lock is released before the tool runs, so a slow tool blocks nobody.
        let tool = self
            .get(name)
            .ok_or_else(|| ToolError::UnknownTool(name.to_owned()))?;
        crate::call::tool(|| {
            crate::call::served().map_or_else(
                || tool.call(input),
                |served| tool.call_served(input, &served),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use alloc::sync::Arc;

    use super::*;

    fn shout() -> impl Tool {
        let spec = ToolSpec::new("shout", "Upper-cases its input.", "{}")
            .replay_safe(true)
            .read_only(true);
        tool_fn(spec, |input| {
            if input.is_empty() {
                return Err(ToolError::InvalidInput("nothing to shout".into()));
            }
            Ok(input.to_uppercase())
        })
    }

    #[test]
    fn dispatches_by_name_and_reports_failures_as_data() {
        let tools = Tools::new();
        tools.insert("shout", Arc::new(shout())).unwrap();

        assert_eq!(tools.call("shout", "hi"), Ok(ToolOutput::text("HI")));
        assert_eq!(tools.specs().len(), 1);
        assert_eq!(
            tools.call("shout", "").unwrap_err().to_string(),
            "invalid input: nothing to shout"
        );
        assert_eq!(
            tools.call("whisper", "hi"),
            Err(ToolError::UnknownTool("whisper".to_owned()))
        );
        assert_eq!(
            ToolError::Denied("no".into()).to_string(),
            "permission denied: no"
        );
        assert_eq!(ToolError::Failed("x".into()).to_string(), "tool failed: x");
    }

    #[test]
    fn a_new_spec_claims_nothing_until_told() {
        let spec = ToolSpec::new("read", "Reads a file.", r#"{"type":"object"}"#);
        assert_eq!(spec.name, "read");
        assert_eq!(spec.description, "Reads a file.");
        assert_eq!(spec.input_schema, r#"{"type":"object"}"#);
        assert!(!spec.replay_safe && !spec.read_only);

        let read = spec.clone().read_only(true);
        assert!(read.read_only && !read.replay_safe);
        let both = read.replay_safe(true);
        assert!(both.read_only && both.replay_safe);
        // Each flag can be taken back, and owned strings are taken as they are.
        assert_eq!(both.replay_safe(false).read_only(false), spec);
        let owned = ToolSpec::new(
            String::from("read"),
            String::from("Reads a file."),
            spec.input_schema.clone(),
        );
        assert_eq!(owned, spec);
    }

    #[test]
    fn text_is_a_result_of_one_text_block() {
        let expected = [Content::Text("hi".to_owned())];
        assert_eq!(ToolOutput::text("hi").content(), expected);
        assert_eq!(ToolOutput::from("hi").content(), expected);
        assert_eq!(ToolOutput::from(String::from("hi")).content(), expected);
        assert_eq!(ToolOutput::from(Content::text("hi")).content(), expected);
        assert_eq!(ToolOutput::text("hi").to_text(), "hi");
        // No blocks is a result too, and not the same as an empty text.
        assert_eq!(ToolOutput::default().content(), []);
        assert_eq!(ToolOutput::default().to_text(), "");
        assert_ne!(ToolOutput::default(), ToolOutput::text(""));
    }

    #[test]
    fn blocks_keep_their_order_and_an_image_stands_as_a_marker_in_text() {
        let png = vec![0x89, b'P', b'N', b'G'];
        let output = ToolOutput::new(vec![
            Content::text("before"),
            Content::image("image/png", png.clone()),
            Content::text("after"),
        ]);
        assert_eq!(
            output.content().get(1),
            Some(&Content::Image {
                mime_type: "image/png".to_owned(),
                data: png.clone(),
            })
        );
        assert_eq!(
            output.to_text(),
            "before\n[image: image/png, 4 bytes]\nafter"
        );
        assert_eq!(output.to_string(), output.to_text());
        assert_eq!(
            Content::image("image/png", png).to_string(),
            "[image: image/png, 4 bytes]"
        );

        let collected: ToolOutput = output.content().iter().cloned().collect();
        assert_eq!(collected, output);
        assert_eq!(ToolOutput::from(output.clone().into_content()), output);
    }

    #[test]
    fn a_tool_built_from_a_closure_may_return_text_or_blocks() {
        let spec = |name: &str| ToolSpec::new(name, "", "{}");
        let text = tool_fn(spec("text"), |_| Ok("plain"));
        let block = tool_fn(spec("block"), |_| {
            Ok(Content::image("image/gif", *b"GIF89a"))
        });
        let blocks = tool_fn(spec("blocks"), |input| {
            Ok(vec![Content::text(input), Content::text("more")])
        });
        let output = tool_fn(spec("output"), |_| Ok(ToolOutput::default()));

        assert_eq!(text.call("{}"), Ok(ToolOutput::text("plain")));
        assert_eq!(
            block.call("{}").unwrap().to_text(),
            "[image: image/gif, 6 bytes]"
        );
        assert_eq!(blocks.call("some").unwrap().to_text(), "some\nmore");
        assert_eq!(output.call("{}").unwrap().content(), []);
    }
}
