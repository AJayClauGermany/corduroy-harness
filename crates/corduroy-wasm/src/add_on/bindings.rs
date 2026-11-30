//! Host-side bindings generated from `wit/corduroy.wit`.

/// What an add-on's `credential` handle stands for. The handle is an index into the
/// instance's list of credential names, so the type itself holds nothing.
#[derive(Debug)]
#[expect(
    unreachable_pub,
    reason = "the generated bindings re-export it with `pub use`, which needs it public"
)]
pub struct Credential;

wasmtime::component::bindgen!({
    path: "../../wit",
    world: "add-on",
    with: {
        "corduroy:add-on/types.credential": crate::add_on::bindings::Credential,
    },
});
