//! The two sides of the protocol, and the framing they share.

mod agent;
mod connected;
mod wire;

pub use agent::{AgentPlugin, agent};
pub use connected::{
    Connect, ConnectedPlugin, DEFAULT_TIMEOUT, END, PERMISSION, POINT, Permissions, START, UPDATE,
    connected,
};
