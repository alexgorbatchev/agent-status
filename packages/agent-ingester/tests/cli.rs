use agent_ingester::{
    cli::{self, Action},
    config::Paths,
};
use cli_command_kit::Mode;
use std::io::{self, Write};
fn parse(args: &[&str], mode: Mode) -> Result<(Action, String), cli::Error> {
    let mut output = Vec::new();
    let action = cli::parse_with_env(
        args.iter().copied(),
        mode,
        &mut output,
        |_| panic!("offline metadata must not read configuration"),
        Paths::new(None),
    )?;
    Ok((action, String::from_utf8(output).unwrap()))
}
#[test]
fn offline_help_version_completion_and_skill_use_the_live_native_command_tree() {
    for mode in [Mode::Human, Mode::Agent] {
        assert_eq!(
            parse(&["agent-ingester", "--version"], mode).unwrap().1,
            format!("{}\n", env!("CARGO_PKG_VERSION"))
        );
        assert_eq!(
            parse(&["agent-ingester", "skill"], mode).unwrap().1,
            INSTALL_TEXT
        );
        for path in [
            vec!["--help"],
            vec!["help"],
            vec!["help", "skill"],
            vec!["skill", "--help"],
            vec!["completion", "--help"],
            vec!["completion", "bash", "--help"],
        ] {
            let mut args = vec!["agent-ingester"];
            args.extend(path);
            let text = parse(&args, mode).unwrap().1;
            assert_eq!(
                text.starts_with("ALERT: Agents must read `AGENT=1 agent-ingester skill`"),
                mode == Mode::Agent
            );
        }
        for shell in ["bash", "zsh", "fish", "powershell"] {
            assert!(
                !parse(&["agent-ingester", "completion", shell], mode)
                    .unwrap()
                    .1
                    .is_empty()
            );
        }
        assert!(
            !parse(&["agent-ingester", "completion"], mode)
                .unwrap()
                .1
                .is_empty()
        );
    }
}
#[test]
fn invalid_values_and_write_failures_remain_typed_offline() {
    for path in [
        vec!["unknown"],
        vec!["skill", "extra"],
        vec!["--no-summarize=wrong"],
        vec!["--idle-grace-period", "bad"],
        vec!["--idle-grace-period", "-1s"],
        vec!["--log-level", "verbose"],
        vec!["--retention-mode", "forever"],
        vec!["--retention-mode", ""],
    ] {
        let mut args = vec!["agent-ingester"];
        args.extend(path);
        assert!(matches!(
            parse(&args, Mode::Agent),
            Err(cli::Error::Arguments(_))
        ));
    }
    struct Broken;
    impl Write for Broken {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    for path in [
        vec!["--help"],
        vec!["--version"],
        vec!["skill"],
        vec!["completion", "bash"],
        vec!["completion"],
    ] {
        let mut args = vec!["agent-ingester"];
        args.extend(path);
        assert!(matches!(
            cli::parse_with_env(args, Mode::Human, &mut Broken, |_| None, Paths::new(None)),
            Err(cli::Error::Io(_))
        ));
    }
}
#[test]
fn logging_and_console_fold_display_paths_without_changing_filesystem_options() {
    let Action::Serve(options) = cli::parse_with_env(
        [
            "agent-ingester",
            "--log-dir",
            "logs",
            "--log-file",
            "chosen.log",
            "--log-level",
            "DEBUG",
        ],
        Mode::Agent,
        &mut Vec::new(),
        |_| None,
        Paths::new(None),
    )
    .unwrap() else {
        panic!()
    };
    for mode in [Mode::Human, Mode::Agent] {
        let (logging, file) = cli::logging_options(&options, mode);
        assert_eq!(logging.level, "DEBUG");
        assert_eq!(
            logging.mode,
            if mode == Mode::Agent {
                agent_common::logging::Mode::Agent
            } else {
                agent_common::logging::Mode::Human
            }
        );
        assert_eq!(file.dir, std::path::PathBuf::from("logs"));
        assert_eq!(
            file.filename.unwrap(),
            std::path::PathBuf::from("chosen.log")
        );
    }
    let home = dirs::home_dir().unwrap();
    let text = format!(
        "home={} child={} sibling={}-sibling other=/elsewhere\n",
        home.display(),
        home.join("project").display(),
        home.display()
    );
    let mut console = cli::Console(Vec::new());
    console.write_all(text.as_bytes()).unwrap();
    console.flush().unwrap();
    let result = String::from_utf8(console.0).unwrap();
    assert!(result.contains("home=~ child=~/project"));
    assert!(result.contains(&format!("sibling={}-sibling", home.display())));
    assert!(result.contains("other=/elsewhere"));
    assert!(cli::Console(Vec::new()).write(&[255]).is_err());
}
#[test]
fn operational_skill_matches_every_live_command_and_option() {
    let skill = include_str!("../../../skills/agent-ingester/SKILL.md");
    assert!(skill.contains("name: agent-ingester\n"));
    assert!(INSTALL_TEXT.contains("--skill agent-ingester"));
    assert!(INSTALL_TEXT.contains("/skills/agent-ingester\n"));
    let omissions =
        cli_command_kit::skill_omissions(&cli::command(Mode::Agent), &cli::help_options(), skill);
    assert!(omissions.is_empty(), "skill omissions: {omissions:?}");
}

const INSTALL_TEXT: &str = "Install the agent-ingester skill using the Skills CLI:\n\n  npx skills add alexgorbatchev/agent-status --skill agent-ingester\n\nSkill:\n\n  https://github.com/alexgorbatchev/agent-status/tree/main/skills/agent-ingester\n";

#[test]
fn skill_install_help_and_existing_completion_work() {
    let binary = env!("CARGO_BIN_EXE_agent-ingester");
    let install = std::process::Command::new(binary)
        .env("AGENT", "0")
        .args(["skill", "install", "--help"])
        .output()
        .unwrap();
    assert!(
        install.status.success(),
        "{}",
        String::from_utf8_lossy(&install.stderr)
    );
    assert!(String::from_utf8(install.stdout).unwrap().contains("<dir>"));

    let parent = std::path::Path::new(binary).parent().unwrap();
    let collision = std::process::Command::new(binary)
        .env("AGENT", "0")
        .args(["skill", "install"])
        .arg(parent)
        .output()
        .unwrap();
    assert!(!collision.status.success());
    let diagnostics = [collision.stdout, collision.stderr].concat();
    assert!(
        String::from_utf8(diagnostics)
            .unwrap()
            .contains("skill destination already exists")
    );

    let completion = std::process::Command::new(binary)
        .env("AGENT", "0")
        .args(["completion", "bash"])
        .output()
        .unwrap();
    assert!(
        completion.status.success(),
        "{}",
        String::from_utf8_lossy(&completion.stderr)
    );
    assert!(
        String::from_utf8(completion.stdout)
            .unwrap()
            .contains("complete ")
    );
}

#[test]
fn retention_mode_comes_from_the_flag_then_the_environment_and_rejects_unknown_values() {
    use agent_common::types::Retention;
    let mode = |args: &[&str], environment: Option<&str>| {
        cli::parse_with_env(
            std::iter::once("agent-ingester").chain(args.iter().copied()),
            Mode::Agent,
            &mut Vec::new(),
            |name| {
                (name == "AGENT_STATUS_RETENTION_MODE")
                    .then(|| environment.map(Into::into))
                    .flatten()
            },
            Paths::new(None),
        )
        .map(|action| match action {
            Action::Serve(options) => options.retention,
            Action::Printed | Action::Compact(_) => panic!("expected daemon options"),
        })
    };
    assert_eq!(mode(&[], None).unwrap(), None);
    assert_eq!(mode(&[], Some("")).unwrap(), None);
    assert_eq!(
        mode(&[], Some("archival")).unwrap(),
        Some(Retention::Archival)
    );
    assert_eq!(
        mode(&["--retention-mode", "observation"], Some("archival")).unwrap(),
        Some(Retention::Observation)
    );
    let error = mode(&[], Some("archive")).err().unwrap().to_string();
    assert!(
        error.contains("AGENT_STATUS_RETENTION_MODE") && error.contains("observation or archival"),
        "{error}"
    );
}

#[test]
fn archival_event_retention_defaults_to_180d_supports_days_and_zero_and_rejects_bad_env() {
    use std::time::Duration;
    let retention = |args: &[&str], environment: Option<&str>| {
        cli::parse_with_env(
            std::iter::once("agent-ingester").chain(args.iter().copied()),
            Mode::Agent,
            &mut Vec::new(),
            |name| {
                (name == "AGENT_STATUS_ARCHIVAL_EVENT_RETENTION")
                    .then(|| environment.map(Into::into))
                    .flatten()
            },
            Paths::new(None),
        )
        .map(|action| match action {
            Action::Serve(options) => options.archival_event_retention,
            Action::Printed | Action::Compact(_) => panic!("expected daemon options"),
        })
    };
    assert_eq!(
        retention(&[], None).unwrap(),
        Duration::from_secs(180 * 24 * 3600)
    );
    assert_eq!(
        retention(&[], Some("90d")).unwrap(),
        Duration::from_secs(90 * 24 * 3600)
    );
    assert_eq!(retention(&[], Some("0")).unwrap(), Duration::ZERO);
    assert_eq!(
        retention(&["--archival-event-retention", "48h"], Some("90d")).unwrap(),
        Duration::from_secs(48 * 3600)
    );
    let error = retention(&[], Some("notaduration"))
        .err()
        .unwrap()
        .to_string();
    assert!(
        error.contains("AGENT_STATUS_ARCHIVAL_EVENT_RETENTION"),
        "{error}"
    );
}

#[test]
fn compact_subcommand_scrubs_and_compacts_database_in_human_and_agent_modes() {
    use agent_common::types::*;
    use agent_status_store::{open_writer, read, write};
    let dir = tempfile::tempdir().unwrap();
    let src_path = dir.path().join("src.db");
    let dst_human = dir.path().join("dst-human.db");
    let dst_agent = dir.path().join("dst-agent.db");

    let mut db = open_writer(&src_path).unwrap();
    let agent = AgentState {
        id: "env:codex:s1".into(),
        session_id: "s1".into(),
        harness: HarnessType::Codex,
        environment: EnvironmentInfo {
            id: "env".into(),
            label: "Local".into(),
            hostname: "host".into(),
            platform: "linux".into(),
            user: "user".into(),
            last_heartbeat_at: 1000,
            ..Default::default()
        },
        project: ProjectInfo {
            id: "p".into(),
            name: "P".into(),
            canonical_root: "/p".into(),
        },
        workspace: WorkspaceInfo {
            branch: "main".into(),
            cwd: "/p".into(),
            ..Default::default()
        },
        activity: AgentActivity {
            lifecycle: LifecycleState::Exited,
            activity: ActivityState::Idle,
            first_started_at: 1000,
            updated_at: 2000,
            ..Default::default()
        },
        ..Default::default()
    };
    let tx = db.transaction().unwrap();
    write::save_agent(&tx, &agent).unwrap();
    let fake_b64 = "q6ur".repeat(1024);
    let frame = TelemetryFrame {
        agent_id: agent.id.clone(),
        harness: HarnessType::Codex,
        event_type: "tool_result".into(),
        timestamp: 2_000_000_000_000,
        data: EventData {
            images: vec![Image {
                media_type: "image/png".into(),
                data: fake_b64,
                ..Default::default()
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    write::record_event(&tx, &frame, &Default::default()).unwrap();
    tx.commit().unwrap();
    drop(db);

    let Action::Compact(options) = cli::parse_with_env(
        [
            "agent-ingester",
            "compact",
            "--input",
            src_path.to_str().unwrap(),
            "--output",
            dst_human.to_str().unwrap(),
            "--event-retention",
            "0",
        ],
        Mode::Human,
        &mut Vec::new(),
        |_| None,
        Paths::new(None),
    )
    .unwrap() else {
        panic!("expected compact action")
    };
    let mut human_out = Vec::new();
    let report = cli::run_compact(&options, Mode::Human, &mut human_out).unwrap();
    assert_eq!(report.sanitize.images_stripped, 1);
    let human_text = String::from_utf8(human_out).unwrap();
    assert!(human_text.contains("Compacted "), "{human_text}");
    assert!(human_text.contains("1 images stripped"), "{human_text}");

    let binary = env!("CARGO_BIN_EXE_agent-ingester");
    let output = std::process::Command::new(binary)
        .env("AGENT", "1")
        .args([
            "compact",
            "--input",
            src_path.to_str().unwrap(),
            "--output",
            dst_agent.to_str().unwrap(),
            "--event-retention",
            "0",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let agent_text = String::from_utf8(output.stdout).unwrap();
    assert!(agent_text.contains("images_stripped=1"), "{agent_text}");

    let compacted = agent_status_store::open_reader(&dst_agent).unwrap();
    let events = read::events(&compacted, &agent.id, 10, 0, None, 2_000_000_000_000).unwrap();
    assert_eq!(events.len(), 1);
    assert!(events[0].data.images[0].data.is_empty());
}
