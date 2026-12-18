//! `alidian-mcp`: the local program AI agents connect to over MCP, which drives
//! the open Alidian tab through it. It speaks MCP to agents (stdio and
//! Streamable HTTP), keeps their files to the folders allowed to them, and
//! carries their calls to the page, where the engine decides each.

pub mod checkpoint;
pub mod cli;
pub mod config;
pub mod doctor;
pub mod http;
pub mod hub;
pub mod install;
pub mod mcp;
pub mod paths;
pub mod setup;
pub mod stdio;
pub mod tools;
pub mod wire;
