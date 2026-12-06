use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::app;
use crate::config::{AppConfig, ConfigOverrides, EnvConfig};
use crate::error::{AppError, AppResult};
use crate::infra::{LogLevel, init_global_logger, log_operation};
use crate::mcp;
use crate::web;

const HELP_TEXT: &str = "\
MyWardrobeHelper

Usage:
  mywardrobehelper [--data-dir PATH] [--host HOST] [--port PORT] [--lan] [--log-level LEVEL] [command]

Commands:
  run          Start the full local stack: browser UI, LAN-ready API, and embedded MCP listener.
  init         Create the external data directory layout and run SQLite migrations.
  doctor       Check config resolution, filesystem readiness, and database schema health.
  logs recent  Show the latest warn/error or failed request/tool records from operations.log.
  serve        Start the local HTTP server for the browser UI and JSON API.
  backup       Copy the current database file into the backups directory.
  export       Write a structured JSON export into the exports directory.
  mcp serve    Start the embedded MCP server over STDIO.
  mcp connect  Bridge STDIO to the local embedded MCP listener started by `run`.
  help         Show this message.

Flags:
  --data-dir PATH  Override the external data directory.
  --host HOST      Override the bind host for `run`, `serve`, and `mcp connect`.
  --port PORT      Override the HTTP bind port; the shared MCP TCP listener uses the next port.
  --lan            With `run` and no explicit host, default to 0.0.0.0 for LAN access.
  --log-level LVL  Set the operational log verbosity: error, warn, info, or debug.
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help,
    Run,
    Init,
    Doctor,
    LogsRecent,
    Serve,
    Backup,
    Export,
    McpServe,
    McpConnect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cli {
    pub command: Command,
    pub config: AppConfig,
}

pub async fn run() -> ExitCode {
    match parse_from_process() {
        Ok(cli) => {
            if !matches!(cli.command, Command::Help | Command::LogsRecent) {
                if let Err(error) = init_global_logger(&cli.config.data_dir, cli.config.log_level) {
                    eprintln!("error: {error}");
                    return ExitCode::from(1);
                }

                log_operation(
                    LogLevel::Info,
                    "cli.startup",
                    "Starting MyWardrobeHelper command",
                    serde_json::json!({
                        "command": command_name(&cli.command),
                        "bind_url": cli.config.bind_url(),
                        "local_url": cli.config.local_url(),
                        "lan_url": cli.config.lan_url(),
                        "data_dir": cli.config.data_dir.display().to_string(),
                        "log_level": cli.config.log_level.as_str(),
                    }),
                );
            }

            match dispatch(cli).await {
                Ok(()) => ExitCode::SUCCESS,
                Err(
                    AppError::InvalidArgument(message) | AppError::InvalidField { message, .. },
                ) => {
                    eprintln!("error: {message}\n");
                    eprintln!("{HELP_TEXT}");
                    ExitCode::from(2)
                }
                Err(error) => {
                    eprintln!("error: {error}");
                    ExitCode::from(1)
                }
            }
        }
        Err(AppError::InvalidArgument(message) | AppError::InvalidField { message, .. }) => {
            eprintln!("error: {message}\n");
            eprintln!("{HELP_TEXT}");
            ExitCode::from(2)
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(1)
        }
    }
}

fn parse_from_process() -> AppResult<Cli> {
    let cwd = env::current_dir()
        .map_err(|error| AppError::io("resolve current working directory", error))?;
    let args: Vec<String> = env::args().skip(1).collect();
    let env_config = EnvConfig::from_process_env()?;

    parse_args(&args, &cwd, env_config)
}

fn parse_args(args: &[String], cwd: &Path, env_config: EnvConfig) -> AppResult<Cli> {
    let mut overrides = ConfigOverrides::default();
    let mut position = 0usize;
    let mut command = None;
    let has_env_host = env_config.host.is_some();

    while position < args.len() {
        match args[position].as_str() {
            "-h" | "--help" | "help" => {
                command = Some(Command::Help);
                position += 1;
            }
            "run" => {
                set_command(&mut command, Command::Run)?;
                position += 1;
            }
            "--data-dir" => {
                let value = next_value(args, &mut position, "--data-dir")?;
                overrides.data_dir = Some(PathBuf::from(value));
            }
            "--host" => {
                let value = next_value(args, &mut position, "--host")?;
                overrides.host = Some(value.to_string());
            }
            "--port" => {
                let value = next_value(args, &mut position, "--port")?;
                let port = value.parse::<u16>().map_err(|_| {
                    AppError::invalid_argument(format!(
                        "--port expects a valid TCP port, got {value}"
                    ))
                })?;

                if port == 0 {
                    return Err(AppError::invalid_argument("--port must be greater than 0"));
                }

                overrides.port = Some(port);
            }
            "--lan" => {
                overrides.lan = true;
                position += 1;
            }
            "--log-level" => {
                let value = next_value(args, &mut position, "--log-level")?;
                overrides.log_level = Some(LogLevel::parse(value)?);
            }
            "init" => {
                set_command(&mut command, Command::Init)?;
                position += 1;
            }
            "doctor" => {
                set_command(&mut command, Command::Doctor)?;
                position += 1;
            }
            "logs" => {
                if position + 1 >= args.len() {
                    return Err(AppError::invalid_argument(
                        "expected `logs recent` for the logging helper command",
                    ));
                }

                match args[position + 1].as_str() {
                    "recent" => {
                        set_command(&mut command, Command::LogsRecent)?;
                        position += 2;
                    }
                    _ => {
                        return Err(AppError::invalid_argument(
                            "expected `logs recent` for the logging helper command",
                        ));
                    }
                }
            }
            "serve" => {
                set_command(&mut command, Command::Serve)?;
                position += 1;
            }
            "backup" => {
                set_command(&mut command, Command::Backup)?;
                position += 1;
            }
            "export" => {
                set_command(&mut command, Command::Export)?;
                position += 1;
            }
            "mcp" => {
                if position + 1 >= args.len() {
                    return Err(AppError::invalid_argument(
                        "expected `mcp serve` or `mcp connect` for the embedded MCP command",
                    ));
                }

                match args[position + 1].as_str() {
                    "serve" => {
                        set_command(&mut command, Command::McpServe)?;
                        position += 2;
                    }
                    "connect" => {
                        set_command(&mut command, Command::McpConnect)?;
                        position += 2;
                    }
                    _ => {
                        return Err(AppError::invalid_argument(
                            "expected `mcp serve` or `mcp connect` for the embedded MCP command",
                        ));
                    }
                }
            }
            other if other.starts_with("--") => {
                return Err(AppError::invalid_argument(format!(
                    "unknown flag `{other}`"
                )));
            }
            other => {
                return Err(AppError::invalid_argument(format!(
                    "unknown command or argument `{other}`"
                )));
            }
        }
    }

    let command = command.unwrap_or(Command::Run);
    if command == Command::Run && overrides.host.is_none() && !has_env_host {
        overrides.lan = true;
    }
    let config = AppConfig::from_sources(overrides, env_config, cwd)?;

    Ok(Cli { command, config })
}

async fn dispatch(cli: Cli) -> AppResult<()> {
    match cli.command {
        Command::Help => {
            println!("{HELP_TEXT}");
            Ok(())
        }
        Command::Run => {
            let context = match app::open_context(cli.config.clone()).await {
                Ok(context) => context,
                Err(AppError::NotInitialized { .. }) => {
                    let report = app::init_app(&cli.config).await?;
                    println!(
                        "Initialized data directory at {}",
                        report.layout.root.display()
                    );
                    app::open_context_after_init(cli.config.clone()).await?
                }
                Err(error) => return Err(error),
            };

            let http_server = web::serve(context.clone());
            let mcp_server = mcp::serve_tcp(context);
            let _ = tokio::try_join!(http_server, mcp_server)?;
            Ok(())
        }
        Command::Init => {
            let report = app::init_app(&cli.config).await?;
            println!(
                "Initialized data directory at {}",
                report.layout.root.display()
            );
            println!("Database file: {}", report.layout.database_file.display());
            println!(
                "Item media directory: {}",
                report.layout.item_media_root.display()
            );
            println!(
                "Backups directory: {}",
                report.layout.backups_root.display()
            );
            println!(
                "Exports directory: {}",
                report.layout.exports_root.display()
            );
            if report.created_database_file {
                println!(
                    "Created SQLite database file at {}",
                    report.layout.database_file.display()
                );
            } else {
                println!(
                    "Reused existing database file at {}",
                    report.layout.database_file.display()
                );
            }
            println!(
                "Applied SQLite migrations: {}",
                report.applied_migration_count
            );
            Ok(())
        }
        Command::Doctor => {
            let report = app::doctor(&cli.config).await;
            let has_failures = report.has_failures();
            println!("Doctor report for {}", report.layout.root.display());
            for check in &report.checks {
                let prefix = match check.status {
                    app::CheckStatus::Pass => "PASS",
                    app::CheckStatus::Warn => "WARN",
                    app::CheckStatus::Fail => "FAIL",
                };
                println!("{prefix} [{}] {}", check.label, check.message);
            }

            if has_failures {
                return Err(AppError::config(
                    "doctor found one or more actionable problems",
                ));
            }

            Ok(())
        }
        Command::LogsRecent => {
            let issues = app::recent_operational_issues(&cli.config, 10)?;
            if issues.is_empty() {
                println!("No recent warn/error or failed request/tool records were found.");
                return Ok(());
            }

            println!(
                "Recent issues from {}:",
                cli.config.data_dir.join("logs/operations.log").display()
            );
            for issue in issues {
                match issue.request_id {
                    Some(request_id) => println!(
                        "{} [{}:{}] {} ({})",
                        issue.level.to_uppercase(),
                        issue.surface,
                        issue.target,
                        issue.summary,
                        request_id
                    ),
                    None => println!(
                        "{} [{}:{}] {}",
                        issue.level.to_uppercase(),
                        issue.surface,
                        issue.target,
                        issue.summary
                    ),
                }
            }
            Ok(())
        }
        Command::Serve => {
            let context = app::open_context(cli.config.clone()).await?;
            web::serve(context).await
        }
        Command::Backup => {
            let report = app::create_backup(&cli.config).await?;
            println!(
                "Created database backup at {}",
                report.backup_file.display()
            );
            println!("Media backup included: {}", report.media_included);
            println!(
                "Media files are not included in the SQLite backup file; back up media/items/ separately."
            );
            Ok(())
        }
        Command::Export => {
            let report = app::export_layout(&cli.config).await?;
            println!(
                "Wrote structured export to {}",
                report.export_file.display()
            );
            println!(
                "Exported {} items, {} locations, {} trips, and {} physical tags.",
                report.item_count,
                report.location_count,
                report.trip_count,
                report.physical_tag_count
            );
            Ok(())
        }
        Command::McpServe => {
            let context = app::open_context(cli.config.clone()).await?;
            mcp::serve(context).await
        }
        Command::McpConnect => mcp::connect(&cli.config).await,
    }
}

fn next_value<'a>(args: &'a [String], position: &mut usize, flag: &str) -> AppResult<&'a str> {
    let value_position = *position + 1;
    let Some(value) = args.get(value_position) else {
        return Err(AppError::invalid_argument(format!(
            "{flag} expects a value"
        )));
    };

    *position += 2;
    Ok(value.as_str())
}

fn set_command(slot: &mut Option<Command>, command: Command) -> AppResult<()> {
    if slot.is_some() {
        return Err(AppError::invalid_argument(
            "only one top-level command may be used at a time",
        ));
    }

    *slot = Some(command);
    Ok(())
}

fn command_name(command: &Command) -> &'static str {
    match command {
        Command::Help => "help",
        Command::Run => "run",
        Command::Init => "init",
        Command::Doctor => "doctor",
        Command::LogsRecent => "logs-recent",
        Command::Serve => "serve",
        Command::Backup => "backup",
        Command::Export => "export",
        Command::McpServe => "mcp-serve",
        Command::McpConnect => "mcp-connect",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{DEFAULT_HOST, DEFAULT_PORT};

    #[test]
    fn parses_init_with_custom_data_dir() {
        let args = vec![
            "init".to_string(),
            "--data-dir".to_string(),
            "custom-data".to_string(),
        ];
        let cwd = Path::new("/tmp/mywardrobehelper-tests");
        let cli = parse_args(&args, cwd, EnvConfig::default()).expect("cli parses");

        assert_eq!(cli.command, Command::Init);
        assert_eq!(cli.config.data_dir, cwd.join("custom-data"));
        assert_eq!(cli.config.host, DEFAULT_HOST);
        assert_eq!(cli.config.port, DEFAULT_PORT);
        assert_eq!(cli.config.log_level, LogLevel::Info);
    }

    #[test]
    fn defaults_to_run_and_lan_when_no_command_is_given() {
        let args = Vec::new();
        let cwd = Path::new("/tmp/mywardrobehelper-tests");
        let cli = parse_args(&args, cwd, EnvConfig::default()).expect("cli parses");

        assert_eq!(cli.command, Command::Run);
        assert_eq!(cli.config.host, crate::config::DEFAULT_LAN_HOST);
        assert_eq!(cli.config.port, DEFAULT_PORT);
    }

    #[test]
    fn parses_mcp_serve_subcommand() {
        let args = vec![
            "--data-dir".to_string(),
            "custom-data".to_string(),
            "mcp".to_string(),
            "serve".to_string(),
        ];
        let cwd = Path::new("/tmp/mywardrobehelper-tests");
        let cli = parse_args(&args, cwd, EnvConfig::default()).expect("cli parses");

        assert_eq!(cli.command, Command::McpServe);
        assert_eq!(cli.config.data_dir, cwd.join("custom-data"));
    }

    #[test]
    fn parses_mcp_connect_subcommand() {
        let args = vec!["mcp".to_string(), "connect".to_string()];
        let cwd = Path::new("/tmp/mywardrobehelper-tests");
        let cli = parse_args(&args, cwd, EnvConfig::default()).expect("cli parses");

        assert_eq!(cli.command, Command::McpConnect);
    }

    #[test]
    fn parses_logs_recent_subcommand() {
        let args = vec!["logs".to_string(), "recent".to_string()];
        let cwd = Path::new("/tmp/mywardrobehelper-tests");
        let cli = parse_args(&args, cwd, EnvConfig::default()).expect("cli parses");

        assert_eq!(cli.command, Command::LogsRecent);
    }

    #[test]
    fn rejects_multiple_commands() {
        let args = vec!["init".to_string(), "doctor".to_string()];
        let cwd = Path::new("/tmp/mywardrobehelper-tests");
        let error = parse_args(&args, cwd, EnvConfig::default()).expect_err("cli should fail");

        assert!(matches!(error, AppError::InvalidArgument(_)));
    }

    #[test]
    fn parses_log_level_override() {
        let args = vec![
            "--log-level".to_string(),
            "debug".to_string(),
            "doctor".to_string(),
        ];
        let cwd = Path::new("/tmp/mywardrobehelper-tests");
        let cli = parse_args(&args, cwd, EnvConfig::default()).expect("cli parses");

        assert_eq!(cli.command, Command::Doctor);
        assert_eq!(cli.config.log_level, LogLevel::Debug);
    }
}
