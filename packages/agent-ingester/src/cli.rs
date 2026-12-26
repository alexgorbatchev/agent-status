//! Native command parsing and service configuration.
use crate::{
    classifier,
    config::{DEFAULT_ARCHIVAL_EVENT_RETENTION, Paths, duration, nonempty, retention_duration},
    summarizer::{self, DisableSource},
};
use agent_common::types::Retention;
use agent_status_store::compact::{CompactOptions as StoreCompactOptions, compact_database};
use clap::{Arg, ArgAction, Command, parser::ValueSource};
use cli_command_kit::{HelpOptions, Mode};
use std::{
    ffi::OsString,
    io::{self, Write},
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const RETENTION_VARIABLE: &str = "AGENT_STATUS_RETENTION_MODE";
const ARCHIVAL_EVENT_RETENTION_VARIABLE: &str = "AGENT_STATUS_ARCHIVAL_EVENT_RETENTION";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Arguments(#[from] clap::Error),
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Store(#[from] agent_status_store::Error),
    #[error(transparent)]
    Runtime(#[from] crate::runtime::Error),
}
pub struct Options {
    pub addr: String,
    pub token: String,
    pub database: PathBuf,
    /// Absent continues the mode saved in the database.
    pub retention: Option<Retention>,
    /// Maximum age for raw telemetry events in archival mode (`Duration::ZERO` disables expiry).
    pub archival_event_retention: Duration,
    pub notify_socket: PathBuf,
    pub herdr_socket: PathBuf,
    pub classifier: classifier::Config,
    pub summarizer: summarizer::Config,
    pub log_level: String,
    pub log_dir: PathBuf,
    pub log_file: PathBuf,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompactOptions {
    pub input: PathBuf,
    pub output: PathBuf,
    pub event_retention: Duration,
}
pub enum Action {
    Printed,
    Serve(Box<Options>),
    Compact(CompactOptions),
}
pub fn help_options() -> HelpOptions {
    HelpOptions {
        disable_completion: true,
        skill: Some(
            cli_command_kit::SkillSource::new("alexgorbatchev/agent-status", "main")
                .expect("the fixed skill source names a GitHub repository"),
        ),
        ..Default::default()
    }
}
pub fn command(mode: Mode) -> Command {
    let mut root = Command::new("agent-ingester")
        .about("Classify, persist, and publish acknowledged agent telemetry")
        .version(env!("CARGO_PKG_VERSION"))
        .args_conflicts_with_subcommands(true);
    for (name, default, description) in [
        ("addr", ":4501", "HTTP/WebSocket listen address"),
        (
            "token",
            "",
            "Bearer authentication token; defaults to AGENT_STATUS_TOKEN or dev-secret-token",
        ),
        (
            "db",
            "",
            "SQLite database path; defaults to XDG data directory",
        ),
        (
            "notify-sock",
            "",
            "Unix notification socket; defaults to XDG runtime directory",
        ),
        (
            "litellm-url",
            "",
            "OpenAI-compatible / LiteLLM proxy base URL",
        ),
        ("litellm-key", "", "OpenAI-compatible / LiteLLM API key"),
        (
            "summarizer-model",
            "",
            "Model override for all configured summarizers",
        ),
        ("log-dir", "", "Rotating log directory"),
        ("log-file", "", "Rotating log file path"),
    ] {
        root = root.arg(
            Arg::new(name)
                .long(name)
                .default_value(default)
                .hide_default_value(true)
                .help(description),
        );
    }
    root = root
        .arg(
            Arg::new("no-summarize")
                .long("no-summarize")
                .action(ArgAction::Set)
                .num_args(0..=1)
                .require_equals(true)
                .default_missing_value("true")
                .default_value("false")
                .value_parser(clap::value_parser!(bool))
                .help("Disable LLM summaries (=false overrides the environment)"),
        )
        .arg(
            Arg::new("idle-grace-period")
                .long("idle-grace-period")
                .default_value("5s")
                .allow_hyphen_values(true)
                .value_parser(duration)
                .help("Grace period before BUSY transitions to IDLE on turn end"),
        )
        .arg(
            Arg::new("retention-mode")
                .long("retention-mode")
                .value_parser(|value: &str| value.parse::<Retention>().map(|_| value.to_string()))
                .help("observation expires history, archival keeps it; defaults to the database's last mode, then observation"),
        )
        .arg(
            Arg::new("archival-event-retention")
                .long("archival-event-retention")
                .default_value("180d")
                .allow_hyphen_values(true)
                .value_parser(retention_duration)
                .help("How long archival mode keeps raw telemetry events before expiring them (sessions and totals stay); 0 disables expiry"),
        )
        .arg(
            Arg::new("log-level")
                .long("log-level")
                .default_value("info")
                .value_parser(|value: &str| {
                    agent_common::logging::parse_level(value)
                        .map(|_| value.to_string())
                        .map_err(|error| error.to_string())
                })
                .help("Minimum log level"),
        )
        .subcommand(
            Command::new("compact")
                .about("Scrub inline images, cap oversized text, compress, deduplicate, and compact a database into a new file")
                .arg(
                    Arg::new("input")
                        .short('i')
                        .long("input")
                        .default_value("")
                        .hide_default_value(true)
                        .help("Source SQLite database path; defaults to the standard runtime database path"),
                )
                .arg(
                    Arg::new("output")
                        .short('o')
                        .long("output")
                        .required(true)
                        .help("Destination SQLite database path (must not already exist)"),
                )
                .arg(
                    Arg::new("event-retention")
                        .long("event-retention")
                        .default_value("180d")
                        .allow_hyphen_values(true)
                        .value_parser(retention_duration)
                        .help("Expire raw telemetry events older than this age while keeping sessions and totals (0 keeps all)"),
                ),
        )
        .subcommand(
            Command::new("completion")
                .about("Generate shell completion scripts")
                .subcommands(
                    ["bash", "zsh", "fish", "powershell"].map(|name| {
                        Command::new(name).about(format!("Generate {name} completion"))
                    }),
                ),
        );
    cli_command_kit::setup(root, mode, &help_options()).expect("static command tree is valid")
}
pub fn parse(
    args: impl IntoIterator<Item = impl Into<OsString> + Clone>,
    mode: Mode,
    output: &mut impl Write,
) -> Result<Action, Error> {
    parse_with_env(
        args,
        mode,
        output,
        |name| match std::env::var(name) {
            Ok(value) => Some(value),
            // Reject a corrupted mode instead of treating it as absent, which could expire history.
            Err(std::env::VarError::NotUnicode(value))
                if matches!(name, RETENTION_VARIABLE | ARCHIVAL_EVENT_RETENTION_VARIABLE) =>
            {
                Some(value.to_string_lossy().into_owned())
            }
            Err(_) => None,
        },
        Paths::capture(),
    )
}
pub fn parse_with_env(
    args: impl IntoIterator<Item = impl Into<OsString> + Clone>,
    mode: Mode,
    mut output: &mut impl Write,
    lookup: impl Fn(&str) -> Option<String>,
    paths: Paths,
) -> Result<Action, Error> {
    let mut root = command(mode);
    let matches = match root.clone().try_get_matches_from(args) {
        Ok(matches) => matches,
        Err(error) if error.kind() == clap::error::ErrorKind::DisplayVersion => {
            writeln!(output, "{}", env!("CARGO_PKG_VERSION"))?;
            return Ok(Action::Printed);
        }
        Err(error) if error.kind() == clap::error::ErrorKind::DisplayHelp => {
            write!(output, "{error}")?;
            return Ok(Action::Printed);
        }
        Err(error) => return Err(error.into()),
    };
    if cli_command_kit::write_skill(&command(mode), &matches, &help_options(), &mut output)? {
        return Ok(Action::Printed);
    }
    if let Some(("compact", sub)) = matches.subcommand() {
        let input = sub
            .get_one::<String>("input")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| paths.database(&lookup));
        let output = PathBuf::from(
            sub.get_one::<String>("output")
                .expect("required output argument"),
        );
        let event_retention = *sub
            .get_one::<Duration>("event-retention")
            .expect("duration argument");
        return Ok(Action::Compact(CompactOptions {
            input,
            output,
            event_retention,
        }));
    }
    if let Some(("completion", matches)) = matches.subcommand() {
        if let Some((name, _)) = matches.subcommand() {
            let shell = match name {
                "bash" => clap_complete::Shell::Bash,
                "zsh" => clap_complete::Shell::Zsh,
                "fish" => clap_complete::Shell::Fish,
                _ => clap_complete::Shell::PowerShell,
            };
            let mut bytes = Vec::new();
            clap_complete::generate(shell, &mut root, "agent-ingester", &mut bytes);
            output.write_all(&bytes)?;
        } else {
            write!(
                output,
                "{}",
                root.find_subcommand_mut("completion")
                    .expect("completion exists")
                    .render_help()
            )?;
        }
        return Ok(Action::Printed);
    }
    let flag = |name: &str| matches.value_source(name) == Some(ValueSource::CommandLine);
    let value = |name: &str| {
        matches
            .get_one::<String>(name)
            .expect("string argument")
            .clone()
    };
    let setting = |name: &str, environments: &[&str], fallback: &str| {
        if flag(name) {
            value(name)
        } else {
            environments
                .iter()
                .find_map(|name| nonempty(&lookup, name))
                .unwrap_or_else(|| fallback.into())
        }
    };
    let disabled = if flag("no-summarize") {
        matches
            .get_one::<bool>("no-summarize")
            .copied()
            .unwrap_or_default()
            .then_some(DisableSource::Flag)
    } else {
        (lookup("AGENT_STATUS_NO_SUMMARIZE").as_deref() == Some("1"))
            .then_some(DisableSource::Environment)
    };
    let mut idle_grace = *matches
        .get_one::<Duration>("idle-grace-period")
        .expect("duration argument");
    if !flag("idle-grace-period")
        && let Some(value) = nonempty(&lookup, "AGENT_STATUS_IDLE_GRACE_PERIOD")
    {
        match duration(&value) {
            Ok(duration) => idle_grace = duration,
            Err(error) => tracing::error!(raw=%value,%error,"invalid_idle_grace_period"),
        }
    }
    let retention = match matches.get_one::<String>("retention-mode") {
        Some(mode) => Some(mode.parse().expect("the argument parser checked the mode")),
        // An unreadable setting must not fall back to a mode that deletes history.
        None => nonempty(&lookup, RETENTION_VARIABLE)
            .map(|value| value.parse())
            .transpose()
            .map_err(|error: String| {
                root.error(
                    clap::error::ErrorKind::InvalidValue,
                    format!("{RETENTION_VARIABLE}: {error}"),
                )
            })?,
    };
    let archival_event_retention = if flag("archival-event-retention") {
        *matches
            .get_one::<Duration>("archival-event-retention")
            .expect("duration argument")
    } else if let Some(value) = nonempty(&lookup, ARCHIVAL_EVENT_RETENTION_VARIABLE) {
        retention_duration(&value).map_err(|error| {
            root.error(
                clap::error::ErrorKind::InvalidValue,
                format!("{ARCHIVAL_EVENT_RETENTION_VARIABLE}: {error}"),
            )
        })?
    } else {
        DEFAULT_ARCHIVAL_EVENT_RETENTION
    };
    let summarizer = summarizer::Config::from_lookup(disabled, |environment| {
        let override_flag = match environment {
            "LITELLM_BASE_URL" | "OPENAI_BASE_URL" => Some("litellm-url"),
            "LITELLM_API_KEY" | "LITELLM_KEY" | "OPENAI_API_KEY" => Some("litellm-key"),
            "AGENT_STATUS_SUMMARIZER_MODEL" => Some("summarizer-model"),
            _ => None,
        };
        if let Some(name) = override_flag
            && flag(name)
        {
            Some(value(name))
        } else {
            lookup(environment)
        }
    });
    Ok(Action::Serve(Box::new(Options {
        addr: setting("addr", &["AGENT_STATUS_INGESTER_ADDR"], ":4501"),
        token: setting("token", &["AGENT_STATUS_TOKEN"], "dev-secret-token"),
        database: if flag("db") {
            value("db").into()
        } else {
            paths.database(&lookup)
        },
        notify_socket: if flag("notify-sock") {
            value("notify-sock").into()
        } else {
            paths.notify_socket(&lookup)
        },
        retention,
        archival_event_retention,
        herdr_socket: paths.herdr_socket(&lookup),
        classifier: classifier::Config {
            idle_grace,
            ..Default::default()
        },
        summarizer,
        log_level: value("log-level"),
        log_dir: setting("log-dir", &["AGENT_STATUS_LOG_DIR"], "").into(),
        log_file: setting("log-file", &["AGENT_STATUS_LOG_FILE"], "").into(),
    })))
}
pub fn logging_options(
    options: &Options,
    mode: Mode,
) -> (
    agent_common::logging::Options,
    agent_common::logging::FileConfig,
) {
    let mut file = agent_common::logging::FileConfig::from_env();
    if !options.log_dir.as_os_str().is_empty() {
        file.dir = options.log_dir.clone();
    }
    if !options.log_file.as_os_str().is_empty() {
        file.filename = Some(options.log_file.clone());
    }
    (
        agent_common::logging::Options {
            service: "ingester".into(),
            level: options.log_level.clone(),
            mode: if mode == Mode::Agent {
                agent_common::logging::Mode::Agent
            } else {
                agent_common::logging::Mode::Human
            },
        },
        file,
    )
}
pub fn run_compact(
    options: &CompactOptions,
    mode: Mode,
    output: &mut impl Write,
) -> Result<agent_status_store::compact::CompactReport, Error> {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(i64::MAX);
    let max_event_age_ms = (!options.event_retention.is_zero())
        .then(|| i64::try_from(options.event_retention.as_millis()).unwrap_or(i64::MAX));
    let report = compact_database(
        &options.input,
        &options.output,
        &StoreCompactOptions {
            max_event_age_ms,
            now_ms,
            ..Default::default()
        },
        |_| {},
    )?;
    if mode == Mode::Agent {
        writeln!(
            output,
            "source_bytes={} output_bytes={} events_read={} events_kept={} events_expired={} images_stripped={} fields_truncated={} blobs_unique={} blobs_deduplicated={}",
            report.source_bytes,
            report.output_bytes,
            report.events_read,
            report.events_kept,
            report.events_expired,
            report.sanitize.images_stripped,
            report.sanitize.fields_truncated,
            report.blobs_unique,
            report.blobs_deduplicated
        )?;
    } else {
        let saved = report.source_bytes.saturating_sub(report.output_bytes);
        let pct = if report.source_bytes > 0 {
            (saved as f64 / report.source_bytes as f64) * 100.0
        } else {
            0.0
        };
        writeln!(
            output,
            "Compacted {} -> {}\n  Size: {} -> {} bytes ({:.1}% saved)\n  Events: {} read, {} kept, {} expired\n  Sanitized: {} images stripped ({} bytes), {} fields truncated\n  Blobs: {} unique, {} deduplicated",
            options.input.display(),
            options.output.display(),
            report.source_bytes,
            report.output_bytes,
            pct,
            report.events_read,
            report.events_kept,
            report.events_expired,
            report.sanitize.images_stripped,
            report.sanitize.image_bytes_removed,
            report.sanitize.fields_truncated,
            report.blobs_unique,
            report.blobs_deduplicated
        )?;
    }
    Ok(report)
}

pub struct Console<W>(pub W);
impl<W: Write> Write for Console<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let text = std::str::from_utf8(bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        self.0
            .write_all(cli_command_kit::display_message(text).as_bytes())?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}
