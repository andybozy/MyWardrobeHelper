use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::error::{AnalysisError, AppResult};
use crate::infra::private_fs;

use super::DEFAULT_CODEX_MODEL;

const DISABLED_FEATURES: &[&str] = &[
    "apps",
    "browser_annotation_api",
    "browser_use",
    "browser_use_external",
    "browser_use_full_cdp_access",
    "code_mode",
    "code_mode_host",
    "computer_use",
    "enable_mcp_apps",
    "hooks",
    "image_generation",
    "in_app_browser",
    "multi_agent",
    "multi_agent_v2",
    "plugin_sharing",
    "plugins",
    "remote_plugin",
    "shell_snapshot",
    "shell_tool",
    "skill_mcp_dependency_install",
    "sleep_tool",
    "tool_suggest",
    "unified_exec",
    "unified_exec_tty",
    "view_image",
    "workspace_dependencies",
];

const ANALYSIS_CONFIG: &[&str] = &[
    "approval_policy=\"never\"",
    "default_permissions=\"wardrobe-photo-analysis\"",
    "permissions.wardrobe-photo-analysis.network.enabled=false",
    "project_root_markers=[]",
    "project_doc_max_bytes=0",
    "shell_environment_policy.inherit=\"none\"",
    "web_search=\"disabled\"",
    "model_provider=\"openai\"",
    "features.skip_host_skill_discovery=true",
    "cloud.skills.enabled=false",
    "orchestrator.mcp.enabled=false",
];

pub(super) fn resolve_command(command_path: &Path) -> AppResult<PathBuf> {
    if command_path.components().count() > 1 {
        return executable(command_path).ok_or_else(|| AnalysisError::Unavailable.into());
    }
    let search_path = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&search_path)
        .filter(|directory| directory.is_absolute())
        .find_map(|directory| executable(&directory.join(command_path)))
        .ok_or_else(|| AnalysisError::Unavailable.into())
}

fn executable(path: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    let with_extension = path
        .extension()
        .is_none()
        .then(|| path.with_extension("exe"));
    #[cfg(windows)]
    let path = with_extension.as_deref().unwrap_or(path);

    let path = fs::canonicalize(path).ok()?;
    let metadata = path.metadata().ok()?;
    if !metadata.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return None;
        }
    }
    #[cfg(windows)]
    if !path
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
    {
        return None;
    }
    Some(path)
}

pub(super) fn analysis_command(
    command_path: &Path,
    run_root: &Path,
    image_path: &Path,
    schema_path: &Path,
    output_path: &Path,
    prompt: &str,
) -> AppResult<Command> {
    let run_root = canonical_run_directory(run_root)?;
    let image_name = input_file(&run_root, image_path)?;
    let schema_name = input_file(&run_root, schema_path)?;
    let output_name = child_name(&run_root, output_path)?;
    // Codex parses --image as a comma-separated path list. A generated basename avoids
    // treating commas in the operator's data directory as delimiters.
    if image_name.to_str().is_none_or(|name| name.contains(',')) {
        return Err(AnalysisError::Unavailable.into());
    }
    let result_file = run_root.join(output_name);
    match fs::symlink_metadata(&result_file) {
        Err(error) if error.kind() == ErrorKind::NotFound => (),
        _ => return Err(AnalysisError::Unavailable.into()),
    }

    let mut command = analysis_options(command_path, &run_root)?;
    command
        .arg("--image")
        .arg(image_name)
        .arg("--output-schema")
        .arg(run_root.join(schema_name))
        .arg("--output-last-message")
        .arg(result_file)
        .arg(prompt);
    Ok(command)
}

pub(super) fn compatibility_command(command_path: &Path, run_root: &Path) -> AppResult<Command> {
    let run_root = canonical_run_directory(run_root)?;
    let mut command = analysis_options(command_path, &run_root)?;
    command.arg("--help");
    Ok(command)
}

fn canonical_run_directory(run_root: &Path) -> AppResult<PathBuf> {
    private_fs::ensure_directory(run_root).map_err(|_| AnalysisError::Unavailable)?;
    fs::canonicalize(run_root).map_err(|_| AnalysisError::Unavailable.into())
}

fn analysis_options(command_path: &Path, run_root: &Path) -> AppResult<Command> {
    let mut command = local_command(command_path)?;
    command.current_dir(run_root).args([
        "exec",
        "--strict-config",
        "--ignore-user-config",
        "--ignore-rules",
        "--skip-git-repo-check",
        "--ephemeral",
        "--color",
        "never",
    ]);
    configure_profile(&mut command, run_root)?;
    command.args(["-m", DEFAULT_CODEX_MODEL]);
    Ok(command)
}

fn configure_profile(command: &mut Command, run_root: &Path) -> AppResult<()> {
    for setting in ANALYSIS_CONFIG {
        command.args(["-c", setting]);
    }
    command.arg("-c").arg(filesystem_setting(run_root)?);
    for feature in DISABLED_FEATURES {
        command.args(["--disable", feature]);
    }
    Ok(())
}

pub(super) fn readiness_command(command_path: &Path) -> AppResult<Command> {
    let mut command = local_command(command_path)?;
    command.args(["login", "status"]);
    Ok(command)
}

fn local_command(command_path: &Path) -> AppResult<Command> {
    let mut command = Command::new(resolve_command(command_path)?);
    command.env_clear();
    // Authentication is handled by the CLI itself. Only locations needed for its local
    // session and standard platform runtime are inherited.
    const ENVIRONMENT: &[&str] = &[
        "HOME",
        "CODEX_HOME",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "XDG_DATA_HOME",
        "XDG_CONFIG_HOME",
        "XDG_RUNTIME_DIR",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "SystemRoot",
        "WINDIR",
    ];
    for key in ENVIRONMENT {
        if let Some(value) = env::var_os(key) {
            command.env(key, value);
        }
    }
    if let Some(path) = env::var_os("PATH")
        && let Ok(path) = env::join_paths(env::split_paths(&path).filter(|path| path.is_absolute()))
    {
        command.env("PATH", path);
    }
    Ok(command)
}

fn child_name<'a>(run_root: &Path, path: &'a Path) -> AppResult<&'a OsStr> {
    let parent = path.parent().ok_or(AnalysisError::Unavailable)?;
    let parent = fs::canonicalize(parent).map_err(|_| AnalysisError::Unavailable)?;
    let basename = path.file_name().ok_or(AnalysisError::Unavailable)?;
    if parent == run_root {
        Ok(basename)
    } else {
        Err(AnalysisError::Unavailable.into())
    }
}

fn input_file<'a>(run_root: &Path, path: &'a Path) -> AppResult<&'a OsStr> {
    let basename = child_name(run_root, path)?;
    private_fs::ensure_private_file_metadata(&run_root.join(basename))
        .map_err(|_| AnalysisError::Unavailable)?;
    Ok(basename)
}

fn filesystem_setting(run_root: &Path) -> AppResult<String> {
    let run_root = run_root.to_str().ok_or(AnalysisError::Unavailable)?;
    #[cfg(windows)]
    let run_root = {
        // Canonical Windows paths normally carry a verbatim prefix. The permission
        // parser interprets its question mark as a glob, so use the equivalent DOS path.
        let local = run_root.strip_prefix(r"\\?\").unwrap_or(run_root);
        if local.starts_with(r"UNC\") || local.starts_with(r"\\") {
            return Err(AnalysisError::Unavailable.into());
        }
        local
    };
    if run_root.chars().any(char::is_control) {
        return Err(AnalysisError::Unavailable.into());
    }
    // A JSON-quoted Unicode string is a TOML basic string for this character range.
    // The path goes in an inline table to avoid the CLI's dotted-key parser.
    let quoted = serde_json::to_string(run_root).map_err(|_| AnalysisError::Unavailable)?;
    Ok(format!(
        "permissions.wardrobe-photo-analysis.filesystem={{\":root\"=\"deny\", \":minimal\"=\"read\", \":tmpdir\"=\"deny\", \":slash_tmp\"=\"deny\", {quoted}=\"read\"}}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn exact_root_is_toml_quoted_as_one_argument() {
        let path = Path::new("/private/tmp/wardrobe \"sunday\"=1,2\\é");
        let setting = filesystem_setting(path).unwrap();
        assert_eq!(
            setting,
            r#"permissions.wardrobe-photo-analysis.filesystem={":root"="deny", ":minimal"="read", ":tmpdir"="deny", ":slash_tmp"="deny", "/private/tmp/wardrobe \"sunday\"=1,2\\é"="read"}"#
        );
        assert!(filesystem_setting(Path::new("/private/tmp/foo\nbad")).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn permission_paths_use_local_windows_names() {
        let local = filesystem_setting(Path::new(r"\\?\C:\Wardrobe data\run")).unwrap();
        assert!(local.contains(r#""C:\\Wardrobe data\\run"="read""#));
        assert!(filesystem_setting(Path::new(r"\\?\UNC\server\share\run")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_inputs_outside_private_workspace_and_existing_output() {
        let root = env::temp_dir().join(format!(
            "wardrobe-codex-test-{:032x}",
            rand::random::<u128>()
        ));
        let workspace = root.join("run");
        private_fs::create_dir_all(&workspace).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());

        let outside = root.join("outside.png");
        let image = workspace.join("image.png");
        let schema = workspace.join("schema.json");
        let output = workspace.join("result.json");
        for file in [&outside, &image, &schema] {
            private_fs::write_new(file, b"synthetic fixture").unwrap();
        }
        let build = |input: &Path| {
            analysis_command(
                Path::new("/bin/sh"),
                &workspace,
                input,
                &schema,
                &output,
                "synthetic fixture",
            )
        };
        let command = build(&image).unwrap();
        let args: Vec<_> = command.get_args().collect();
        assert!(args.contains(&OsStr::new("--ignore-user-config")));
        assert!(args.contains(&OsStr::new("--strict-config")));
        assert!(!args.contains(&OsStr::new("--sandbox")));
        assert!(args.windows(2).any(|args| args == ["--image", "image.png"]));
        let probe = compatibility_command(Path::new("/bin/sh"), &workspace).unwrap();
        let probe_args: Vec<_> = probe.get_args().collect();
        let image_option = args.iter().position(|arg| *arg == "--image").unwrap();
        assert_eq!(&probe_args[..image_option], &args[..image_option]);
        assert_eq!(probe_args[image_option], "--help");
        assert!(build(&outside).is_err());
        let alias = workspace.join("linked.png");
        std::os::unix::fs::symlink(&outside, &alias).unwrap();
        assert!(build(&alias).is_err());
        let _ = fs::remove_file(alias);
        private_fs::write_new(&output, b"existing output").unwrap();
        assert!(build(&image).is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires a locally installed Codex CLI supporting permission profiles"]
    fn native_codex_enforces_analysis_profile() {
        use std::net::{TcpListener, TcpStream};
        use std::time::Duration;

        let fixture = env::temp_dir().join(format!(
            "wardrobe-codex-native-{:032x}",
            rand::random::<u128>()
        ));
        let private_home = fixture.join("home");
        let private_codex_home = private_home.join(".codex");
        let workspace = fixture.join("analysis \"fixture\",=1");
        private_fs::create_dir_all(&private_codex_home).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(fixture.clone());
        private_fs::create_dir_all(&workspace).unwrap();
        let workspace = canonical_run_directory(&workspace).unwrap();

        let selected = workspace.join("selected");
        let sibling = canonical_run_directory(&fixture)
            .unwrap()
            .join("unselected");
        private_fs::write_new(&selected, b"selected fixture").unwrap();
        private_fs::write_new(&sibling, b"unselected fixture").unwrap();

        let codex = resolve_command(Path::new("codex")).unwrap();
        let sandbox = |program: &str| {
            let mut command = Command::new(&codex);
            command
                .env_clear()
                .env("HOME", &private_home)
                .env("CODEX_HOME", &private_codex_home)
                .env("PATH", "/usr/bin:/bin:/opt/homebrew/bin:/usr/local/bin")
                .env("LC_ALL", "C")
                .current_dir(&workspace)
                .stdin(std::process::Stdio::null());
            configure_profile(&mut command, &workspace).unwrap();
            command
                .args([
                    "sandbox",
                    "--log-denials",
                    "-P",
                    "wardrobe-photo-analysis",
                    "-C",
                ])
                .arg(&workspace)
                .arg(program);
            command
        };

        let read = sandbox("/bin/cat").arg(&selected).output().unwrap();
        assert!(read.status.success(), "selected file read failed");
        assert_eq!(read.stdout, b"selected fixture");
        let read = sandbox("/bin/cat").arg(&sibling).output().unwrap();
        assert!(!read.status.success());
        assert!(read.stdout.is_empty());
        assert!(String::from_utf8_lossy(&read.stderr).contains("Operation not permitted"));

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let host_connection = TcpStream::connect_timeout(&address, Duration::from_secs(1)).unwrap();
        let _accepted = listener.accept().unwrap();
        drop(host_connection);
        listener.set_nonblocking(true).unwrap();

        let attempt = sandbox("/usr/bin/curl")
            .args(["--verbose", "--max-time", "2"])
            .arg(format!("http://{address}"))
            .output()
            .unwrap();
        assert!(!attempt.status.success());
        assert!(
            String::from_utf8_lossy(&attempt.stderr)
                .contains(&format!("network-outbound remote:*:{}", address.port())),
            "sandbox failed to demonstrate a network permission denial"
        );
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }
}
