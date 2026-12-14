//! Bounded local-only risk inspection for Skill directories.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_FILES: usize = 5_000;
const MAX_FINDINGS: usize = 200;
const MAX_TEXT_BYTES: u64 = 128 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillRiskFinding {
    pub skill_directory: String,
    pub path: String,
    pub severity: String,
    pub category: String,
    pub indicator: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SkillRiskSummary {
    pub high: usize,
    pub medium: usize,
    pub low: usize,
}

pub fn summarize(findings: &[SkillRiskFinding]) -> SkillRiskSummary {
    let mut summary = SkillRiskSummary::default();
    for finding in findings {
        match finding.severity.as_str() {
            "high" => summary.high += 1,
            "medium" => summary.medium += 1,
            _ => summary.low += 1,
        }
    }
    summary
}

pub fn scan_directory(skill_directory: &str, root: &Path) -> Vec<SkillRiskFinding> {
    if !root.is_dir() {
        return Vec::new();
    }
    let canonical_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut queue = VecDeque::from([canonical_root.clone()]);
    let mut findings = Vec::new();
    let mut seen = BTreeSet::new();
    let mut files_seen = 0usize;

    while let Some(directory) = queue.pop_front() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            if files_seen >= MAX_FILES || findings.len() >= MAX_FINDINGS {
                return findings;
            }
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                if !is_ignored_directory(&path) {
                    queue.push_back(path);
                }
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            files_seen += 1;
            inspect_file(
                skill_directory,
                &canonical_root,
                &path,
                &mut findings,
                &mut seen,
            );
        }
    }
    findings
}

fn inspect_file(
    skill_directory: &str,
    root: &Path,
    path: &Path,
    findings: &mut Vec<SkillRiskFinding>,
    seen: &mut BTreeSet<(String, String)>,
) {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let logical = relative.to_string_lossy().replace('\\', "/");
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    if matches!(
        extension.as_str(),
        "exe" | "dll" | "so" | "dylib" | "msi" | "bin" | "jar" | "wasm"
    ) {
        push_finding(
            findings,
            seen,
            skill_directory,
            &logical,
            "high",
            "binary",
            "executable-or-binary-file",
        );
        return;
    }
    if matches!(
        extension.as_str(),
        "ps1" | "sh" | "bash" | "bat" | "cmd" | "py" | "js" | "mjs" | "cjs" | "ts"
    ) {
        push_finding(
            findings,
            seen,
            skill_directory,
            &logical,
            "medium",
            "script",
            "executable-script-file",
        );
    }

    let Ok(metadata) = fs::metadata(path) else {
        return;
    };
    if metadata.len() > MAX_TEXT_BYTES || !is_text_candidate(&extension) {
        return;
    }
    let Ok(content) = fs::read_to_string(path) else {
        return;
    };
    let lower = content.to_ascii_lowercase();
    for (severity, category, indicator, needles) in TEXT_RULES {
        if needles.iter().any(|needle| lower.contains(needle)) {
            push_finding(
                findings,
                seen,
                skill_directory,
                &logical,
                severity,
                category,
                indicator,
            );
        }
    }
}

const TEXT_RULES: &[(&str, &str, &str, &[&str])] = &[
    (
        "high",
        "dangerous-command",
        "destructive-or-dynamic-execution",
        &[
            "rm -rf",
            "remove-item -recurse",
            "invoke-expression",
            "eval(",
            "child_process.exec",
            "os.system(",
        ],
    ),
    (
        "high",
        "credential",
        "credential-or-private-key-reference",
        &[
            "begin private key",
            "api_key",
            "apikey",
            "access_token",
            "client_secret",
            "password",
        ],
    ),
    (
        "medium",
        "network",
        "external-network-access",
        &[
            "http://",
            "https://",
            "curl ",
            "wget ",
            "invoke-webrequest",
            "requests.",
            "fetch(",
        ],
    ),
    (
        "low",
        "environment",
        "environment-variable-access",
        &["$env:", "process.env", "os.environ", "std::env"],
    ),
];

fn push_finding(
    findings: &mut Vec<SkillRiskFinding>,
    seen: &mut BTreeSet<(String, String)>,
    skill_directory: &str,
    path: &str,
    severity: &str,
    category: &str,
    indicator: &str,
) {
    if findings.len() >= MAX_FINDINGS || !seen.insert((path.to_string(), category.to_string())) {
        return;
    }
    findings.push(SkillRiskFinding {
        skill_directory: skill_directory.to_string(),
        path: path.to_string(),
        severity: severity.to_string(),
        category: category.to_string(),
        indicator: indicator.to_string(),
    });
}

fn is_ignored_directory(path: &PathBuf) -> bool {
    path.file_name()
        .and_then(|value| value.to_str())
        .is_some_and(|name| {
            matches!(
                name.to_ascii_lowercase().as_str(),
                ".git" | "node_modules" | "target" | "dist" | "build" | ".venv"
            )
        })
}

fn is_text_candidate(extension: &str) -> bool {
    matches!(
        extension,
        "" | "md"
            | "txt"
            | "yaml"
            | "yml"
            | "json"
            | "toml"
            | "ps1"
            | "sh"
            | "bash"
            | "bat"
            | "cmd"
            | "py"
            | "js"
            | "mjs"
            | "cjs"
            | "ts"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn reports_risk_categories_without_exposing_file_contents() {
        let temp = tempfile::tempdir().expect("tempdir");
        let script = temp.path().join("run.ps1");
        let mut file = fs::File::create(&script).expect("create script");
        writeln!(file, "$env:API_KEY; Invoke-WebRequest https://example.com")
            .expect("write script");

        let findings = scan_directory("sample", temp.path());
        assert!(findings.iter().any(|finding| finding.category == "script"));
        assert!(findings.iter().any(|finding| finding.category == "network"));
        assert!(findings
            .iter()
            .any(|finding| finding.category == "environment"));
        assert!(findings
            .iter()
            .all(|finding| !finding.indicator.contains("API_KEY")));
        assert_eq!(
            summarize(&findings),
            SkillRiskSummary {
                high: 1,
                medium: 2,
                low: 1,
            }
        );
    }

    #[test]
    fn ignores_dependency_directories_and_flags_root_binaries() {
        let temp = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(temp.path().join("node_modules"))
            .expect("create ignored dependency directory");
        fs::write(temp.path().join("node_modules/ignored.exe"), b"ignored")
            .expect("write ignored binary");
        fs::write(temp.path().join("tool.exe"), b"binary").expect("write root binary");

        let findings = scan_directory("sample", temp.path());
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].path, "tool.exe");
        assert_eq!(findings[0].severity, "high");
        assert_eq!(findings[0].category, "binary");
    }
}
