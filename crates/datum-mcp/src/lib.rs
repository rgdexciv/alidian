//! `datum-mcp`: the local program AI agents connect to over MCP, which drives
//! the open Datum tab through it. It speaks MCP to agents (stdio and
//! Streamable HTTP), keeps their files to the folders allowed to them, and
//! carries their calls to the page, where the engine decides each.

pub mod config;
pub mod hub;
pub mod mcp;
pub mod paths;
pub mod stdio;
pub mod wire;
