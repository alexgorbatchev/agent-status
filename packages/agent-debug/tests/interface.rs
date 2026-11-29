use agent_debug::{cli, output::Format};
use cli_command_kit::Mode;

#[test]
fn operational_skill_tracks_live_commands_flags_and_installation_pointer() {
    let text = concat!(
        include_str!("../../../skills/agent-debug/SKILL.md"),
        "\n",
        include_str!("../../../skills/agent-debug/references/help.md")
    );
    assert!(text.starts_with("---\nname: agent-debug\n"));
    let omissions =
        cli_command_kit::skill_omissions(&cli::command(Mode::Agent), &cli::help_options(), text);
    assert!(omissions.is_empty(), "{omissions:?}");
    assert!(std::path::Path::new("../../skills/agent-debug/references/setup.md").is_file());
    for mode in [Mode::Human, Mode::Agent] {
        let mut output = Vec::new();
        let format = Format {
            mode,
            width: 80,
            color: false,
            home: None,
        };
        assert!(
            cli::parse(["agent-debug", "skill"], &format, &mut output)
                .unwrap()
                .is_none()
        );
        assert_eq!(output, INSTALL_TEXT.as_bytes());
        assert!(cli::parse(["agent-debug", "skill", "extra"], &format, &mut Vec::new()).is_err());
    }
}

#[tokio::test]
async fn every_help_path_and_bare_subject_uses_the_native_agent_alert() {
    fn paths(command: &clap::Command, path: Vec<String>, found: &mut Vec<Vec<String>>) {
        found.push(path.clone());
        for child in command.get_subcommands() {
            let mut path = path.clone();
            path.push(child.get_name().into());
            paths(child, path, found);
        }
    }
    let mut all = Vec::new();
    paths(
        &cli::command(Mode::Agent),
        vec!["agent-debug".into()],
        &mut all,
    );
    let format = Format {
        mode: Mode::Agent,
        width: 80,
        color: false,
        home: None,
    };
    for mut path in all {
        // Clap's generated help subtree is a command path, rather than an
        // executable domain command accepting another --help option.
        if !path.iter().any(|segment| segment == "help") {
            path.push("--help".into());
        }
        let mut out = Vec::new();
        assert!(
            cli::parse(path.clone(), &format, &mut out)
                .unwrap()
                .is_none(),
            "{path:?}"
        );
        assert!(
            out.starts_with(b"ALERT: Agents must read `AGENT=1 agent-debug skill`"),
            "{path:?}"
        );
    }
    for subject in [
        "",
        "session",
        "fleet",
        "event",
        "db",
        "scanner",
        "process",
        "agent",
        "completion",
    ] {
        let mut args = vec!["agent-debug"];
        if !subject.is_empty() {
            args.push(subject);
        }
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(
            cli::run(
                args,
                &tokio_util::sync::CancellationToken::new(),
                &format,
                &mut out,
                &mut err
            )
            .await,
            0
        );
        assert!(
            out.starts_with(b"ALERT: Agents must read `AGENT=1 agent-debug skill`"),
            "{subject}"
        );
        assert!(err.is_empty());
    }
}

const INSTALL_TEXT: &str = "Install the agent-debug skill using the Skills CLI:\n\n  npx skills add alexgorbatchev/agent-status --skill agent-debug\n\nSkill:\n\n  https://github.com/alexgorbatchev/agent-status/tree/main/skills/agent-debug\n";

#[test]
fn skill_install_help_and_existing_completion_work() {
    let binary = env!("CARGO_BIN_EXE_agent-debug");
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
