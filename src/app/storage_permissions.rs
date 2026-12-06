use super::{AppLayout, DoctorCheck};

#[cfg(not(unix))]
pub(super) fn inspect(_layout: &AppLayout, repair: bool) -> Vec<DoctorCheck> {
    let message = "Unix permission modes are unavailable on this platform. Manage access to the data directory using the operating system.";
    vec![if repair {
        super::fail("storage_permissions", message.to_owned())
    } else {
        super::warn("storage_permissions", message.to_owned())
    }]
}

#[cfg(unix)]
pub(super) fn inspect(layout: &AppLayout, repair: bool) -> Vec<DoctorCheck> {
    let mut scan = unix::Scan {
        checks: Vec::new(),
        repair,
    };
    if !scan.directory(&layout.root) {
        if scan.checks.is_empty() && repair {
            scan.checks.push(super::fail(
                "storage_permissions",
                "Data directory does not exist. Run init first.".to_owned(),
            ));
        }
        return scan.checks;
    }
    scan.file(&layout.database_file);
    for sidecar in crate::db::sidecars(&layout.database_file) {
        scan.file(&sidecar);
    }
    scan.file(&layout.root.join(".runtime.lock"));

    if scan.directory(&layout.media_root) {
        scan.file(&layout.media_root.join(".recovery.lock"));
        scan.tree(&layout.item_media_root);
    }
    for file in scan.children(&layout.backups_root, |name| {
        name.starts_with("wardrobe-") && name.ends_with(".sqlite3")
    }) {
        scan.file(&file);
        for sidecar in crate::db::sidecars(&file) {
            scan.file(&sidecar);
        }
    }
    for file in scan.children(&layout.exports_root, |name| {
        name.starts_with("wardrobe-export-") && name.ends_with(".json")
    }) {
        scan.file(&file);
    }

    if scan.directory(&layout.logs_root) {
        scan.file(&layout.logs_root.join(".logger.lock"));
        for file in [&layout.operations_log_file, &layout.audit_log_file] {
            scan.file(file);
            for index in 1..=3 {
                let mut rotated = file.as_os_str().to_os_string();
                rotated.push(format!(".{index}"));
                scan.file(rotated.as_ref());
            }
        }
    }

    if scan.directory(&layout.certs_root) {
        for file in [
            &layout.ca_cert_file,
            &layout.ca_key_file,
            &layout.certs_root.join(".authority.lock"),
        ] {
            scan.file(file);
        }
        for generation in scan.children(&layout.certs_root.join("generations"), |name| {
            name.len() == 64
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
        }) {
            if scan.directory(&generation) {
                for name in ["ca-cert.pem", "ca-key.pem", "previous-fingerprint"] {
                    scan.file(&generation.join(name));
                }
            }
        }
    }
    for run in scan.children(&layout.root.join("codex"), |name| {
        name.starts_with("analysis-")
    }) {
        scan.tree(&run);
    }
    if scan.directory(&layout.root.join("mcp-bridge")) {
        scan.file(&layout.root.join("mcp-bridge/credential"));
    }

    if scan.checks.is_empty() {
        scan.checks.push(super::pass(
            "storage_permissions",
            "Managed storage paths have private Unix permissions.".to_owned(),
        ));
    }
    scan.checks
}

#[cfg(unix)]
mod unix {
    use std::fs;
    use std::io::ErrorKind;
    use std::path::{Path, PathBuf};

    use crate::infra::private_fs;

    use super::super::{DoctorCheck, fail, pass, warn};

    pub(super) struct Scan {
        pub(super) checks: Vec<DoctorCheck>,
        pub(super) repair: bool,
    }

    impl Scan {
        pub(super) fn file(&mut self, path: &Path) {
            self.visit(path, false);
        }

        pub(super) fn directory(&mut self, path: &Path) -> bool {
            self.visit(path, true)
        }

        fn visit(&mut self, path: &Path, directory: bool) -> bool {
            let result = private_fs::inspect_mode(path, directory, self.repair);
            match result {
                Ok(None) => true,
                Ok(Some((previous, expected))) => {
                    let path = path.display();
                    let check = if self.repair {
                        pass(
                            "storage_permissions",
                            format!("{path} mode {previous:04o} -> {expected:04o}"),
                        )
                    } else {
                        warn(
                            "storage_permissions",
                            format!(
                                "{path} mode {previous:04o}; expected {expected:04o}. Run doctor --fix-permissions."
                            ),
                        )
                    };
                    self.checks.push(check);
                    // A legacy directory writable by other users is only descended after repair.
                    self.repair || !directory || previous & 0o022 == 0
                }
                Err(error) if error.kind() == ErrorKind::NotFound => false,
                Err(error) => {
                    self.checks.push(fail(
                        "storage_permissions",
                        format!("Refused {}: {error}", path.display()),
                    ));
                    false
                }
            }
        }

        pub(super) fn children(
            &mut self,
            path: &Path,
            matches: impl Fn(&str) -> bool,
        ) -> Vec<PathBuf> {
            if !self.directory(path) {
                return Vec::new();
            }
            self.entries(path)
                .into_iter()
                .filter(|child| {
                    child
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(&matches)
                })
                .collect()
        }

        pub(super) fn tree(&mut self, root: &Path) {
            if !self.directory(root) {
                return;
            }
            let mut pending = self.entries(root);
            while let Some(path) = pending.pop() {
                match fs::symlink_metadata(&path) {
                    Ok(metadata) if metadata.is_dir() => {
                        if self.directory(&path) {
                            pending.extend(self.entries(&path));
                        }
                    }
                    Ok(_) => self.file(&path),
                    Err(error) if error.kind() == ErrorKind::NotFound => (),
                    Err(error) => self.report_inspection(&path, &error),
                }
            }
        }

        fn entries(&mut self, path: &Path) -> Vec<PathBuf> {
            let mut paths = Vec::new();
            match fs::read_dir(path) {
                Ok(entries) => {
                    for entry in entries {
                        match entry {
                            Ok(entry) => paths.push(entry.path()),
                            Err(error) => self.report_inspection(path, &error),
                        }
                    }
                }
                Err(error) => self.report_inspection(path, &error),
            }
            paths.sort_unstable();
            paths
        }

        fn report_inspection(&mut self, path: &Path, error: &std::io::Error) {
            self.checks.push(fail(
                "storage_permissions",
                format!("Cannot inspect {}: {error}", path.display()),
            ));
        }
    }
}
