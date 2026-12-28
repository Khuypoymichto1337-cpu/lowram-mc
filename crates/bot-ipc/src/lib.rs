//! Typed IPC protocol, owner-allowlisted chat command parser, and Carpet bridge.

use lowram_bot_tasks::{BlockPos, BotTask};
use lowram_core::BotTier;

/// Default Windows Named Pipe path for the shared `lowram-swarm` daemon.
pub const DEFAULT_WIN_PIPE: &str = r"\\.\pipe\lowram-swarm";

/// Addressing target for a swarm command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BotTarget {
    Single(String),
    Group(String),
    All,
}

/// Control-plane command sent over IPC or parsed from owner-allowlisted in-game chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwarmCommand {
    Spawn {
        tier: BotTier,
        group: String,
        count: usize,
        prefix: String,
    },
    AssignTask {
        target: BotTarget,
        task: BotTask,
    },
    Stop {
        target: BotTarget,
    },
    Status,
}

/// Format a Tier 0 `fabric-carpet` `/player` command for a bot.
pub fn format_carpet_spawn(name: &str) -> String {
    format!("/player {name} spawn")
}

pub fn format_carpet_stop(name: &str) -> String {
    format!("/player {name} kill")
}

pub fn format_carpet_task(name: &str, task: &BotTask) -> Option<String> {
    match task {
        BotTask::AfkAction {
            action,
            interval_ticks,
        } => Some(format!("/player {name} {action} interval {interval_ticks}")),
        BotTask::Idle => Some(format!("/player {name} stop")),
        _ => None,
    }
}

/// Error returned when parsing or authorizing an in-game chat command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatCommandError {
    NotACommand,
    UnauthorizedSender(String),
    InvalidSyntax(String),
}

/// Parse an owner-allowlisted in-game chat/whisper command prefixed with `!`.
///
/// Examples:
/// - `!swarm status`
/// - `!all stop`
/// - `!@miners follow Steve`
/// - `!@miners quarry 100 64 100 132 40 132`
/// - `!miner_01 mine iron_ore 64`
/// - `!hauler_01 deposit 10 64 10`
/// - `!@loaders afk attack 12`
pub fn parse_chat_command(
    sender: &str,
    message: &str,
    owner_allowlist: &[String],
) -> Result<SwarmCommand, ChatCommandError> {
    let trimmed = message.trim();
    let Some(rest) = trimmed.strip_prefix('!') else {
        return Err(ChatCommandError::NotACommand);
    };

    if !owner_allowlist
        .iter()
        .any(|o| o.eq_ignore_ascii_case(sender))
    {
        return Err(ChatCommandError::UnauthorizedSender(sender.to_owned()));
    }

    let tokens: Vec<&str> = rest.split_whitespace().collect();
    if tokens.is_empty() {
        return Err(ChatCommandError::InvalidSyntax("empty command".to_owned()));
    }

    if tokens[0].eq_ignore_ascii_case("swarm") && tokens.get(1) == Some(&"status") {
        return Ok(SwarmCommand::Status);
    }

    let target = if tokens[0].eq_ignore_ascii_case("all") {
        BotTarget::All
    } else if let Some(group) = tokens[0].strip_prefix('@') {
        if group.is_empty() {
            return Err(ChatCommandError::InvalidSyntax("empty @group".to_owned()));
        }
        BotTarget::Group(group.to_owned())
    } else {
        BotTarget::Single(tokens[0].to_owned())
    };

    let verb = tokens
        .get(1)
        .ok_or_else(|| ChatCommandError::InvalidSyntax("missing verb".to_owned()))?
        .to_ascii_lowercase();
    let args = &tokens[2..];

    let task = match verb.as_str() {
        "stop" => return Ok(SwarmCommand::Stop { target }),
        "idle" => BotTask::Idle,
        "goto" => BotTask::Goto(parse_pos(args, 0)?),
        "follow" => {
            let who = args
                .first()
                .ok_or_else(|| ChatCommandError::InvalidSyntax("follow requires target".to_owned()))?;
            let resolved = if *who == "me" { sender } else { *who };
            BotTask::Follow {
                target: resolved.to_owned(),
            }
        }
        "afk" => {
            let action = args.first().copied().unwrap_or("attack").to_owned();
            let interval_ticks = args
                .get(1)
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(20);
            BotTask::AfkAction {
                action,
                interval_ticks,
            }
        }
        "mine" => {
            let block_id = (*args
                .first()
                .ok_or_else(|| ChatCommandError::InvalidSyntax("mine requires block id".to_owned()))?)
                .to_owned();
            let count = args.get(1).and_then(|s| s.parse::<u32>().ok());
            BotTask::Mine { block_id, count }
        }
        "quarry" => {
            let from = parse_pos(args, 0)?;
            let to = parse_pos(args, 3)?;
            let deposit_chest = if args.len() >= 9 {
                Some(parse_pos(args, 6)?)
            } else {
                None
            };
            BotTask::Quarry {
                from,
                to,
                deposit_chest,
            }
        }
        "deposit" => BotTask::Deposit {
            chest: parse_pos(args, 0)?,
        },
        other => {
            return Err(ChatCommandError::InvalidSyntax(format!(
                "unknown verb '{other}'"
            )));
        }
    };

    Ok(SwarmCommand::AssignTask { target, task })
}

fn parse_pos(args: &[&str], offset: usize) -> Result<BlockPos, ChatCommandError> {
    let slice = args
        .get(offset..offset + 3)
        .ok_or_else(|| ChatCommandError::InvalidSyntax("expected <x> <y> <z>".to_owned()))?;
    let parse_i32 = |s: &str| {
        s.parse::<i32>()
            .map_err(|_| ChatCommandError::InvalidSyntax(format!("invalid coord '{s}'")))
    };
    Ok(BlockPos::new(
        parse_i32(slice[0])?,
        parse_i32(slice[1])?,
        parse_i32(slice[2])?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owners() -> Vec<String> {
        vec!["Steve".to_owned()]
    }

    #[test]
    fn rejects_unauthorized_sender() {
        let err = parse_chat_command("Griefer", "!all stop", &owners()).unwrap_err();
        assert_eq!(
            err,
            ChatCommandError::UnauthorizedSender("Griefer".to_owned())
        );
    }

    #[test]
    fn parses_group_quarry_and_follow_me() {
        let cmd = parse_chat_command(
            "Steve",
            "!@miners quarry 10 64 10 20 50 20",
            &owners(),
        )
        .unwrap();
        assert_eq!(
            cmd,
            SwarmCommand::AssignTask {
                target: BotTarget::Group("miners".to_owned()),
                task: BotTask::Quarry {
                    from: BlockPos::new(10, 64, 10),
                    to: BlockPos::new(20, 50, 20),
                    deposit_chest: None,
                },
            }
        );

        let follow = parse_chat_command("steve", "!@guards follow me", &owners()).unwrap();
        assert_eq!(
            follow,
            SwarmCommand::AssignTask {
                target: BotTarget::Group("guards".to_owned()),
                task: BotTask::Follow {
                    target: "steve".to_owned(),
                },
            }
        );
    }

    #[test]
    fn formats_carpet_afk_commands() {
        let cmd = format_carpet_task(
            "afk_01",
            &BotTask::AfkAction {
                action: "attack".to_owned(),
                interval_ticks: 12,
            },
        );
        assert_eq!(cmd.as_deref(), Some("/player afk_01 attack interval 12"));
        assert_eq!(format_carpet_spawn("afk_01"), "/player afk_01 spawn");
    }
}
