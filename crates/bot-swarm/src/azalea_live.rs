//! Feature-gated live Azalea 26.2 headless swarm runner.
//!
//! Compile with nightly Rust:
//!   `cargo +nightly build -p lowram-bot-swarm --features azalea-live`
//!
//! Keeps all Tier 1 bots inside **one** shared Tokio/Bevy process (zero JVM, zero GPU).

#![cfg(feature = "azalea-live")]

use azalea::prelude::*;
use std::net::SocketAddr;

/// Configuration for launching a shared-process Azalea 26.2 bot swarm.
#[derive(Debug, Clone)]
pub struct AzaleaSwarmConfig {
    pub server_addr: SocketAddr,
    pub bot_names: Vec<String>,
    pub owner_allowlist: Vec<String>,
}

/// Shared bot state attached to each Azalea ECS entity.
#[derive(Default, Clone, Component)]
pub struct WorkerState {
    pub name: String,
}

/// Connect all configured offline bots to a Minecraft 26.2 server in a single process.
pub fn run_swarm(cfg: AzaleaSwarmConfig) -> eyre::Result<()> {
    let mut builder = SwarmBuilder::new();
    for name in &cfg.bot_names {
        let account = Account::offline(name);
        builder = builder.add_account_with_state(
            account,
            WorkerState {
                name: name.clone(),
            },
        );
    }
    builder
        .set_handler(handle_bot_event)
        .start(cfg.server_addr)
}

async fn handle_bot_event(_bot: Client, event: Event, _state: WorkerState) -> eyre::Result<()> {
    if let Event::Chat(chat) = event {
        let _msg = chat.message().to_string();
        // Forward owner-allowlisted messages into lowram_bot_ipc::parse_chat_command
        // and apply through SwarmCoordinator.
    }
    Ok(())
}
