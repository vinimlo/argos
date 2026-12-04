//! A workflow that runs on `pull_request` and may pick a self-hosted runner picks it only for a
//! pull request from the repository itself. On a public repository anyone can open a pull request
//! from a fork, and its code would otherwise run on the owner's own machine.

use std::fs;
use std::path::{Path, PathBuf};

/// What a `runs-on` that may name a self-hosted runner must also check: the pull request's head
/// lives in this repository.
const SAME_REPOSITORY: &str = "github.event.pull_request.head.repo.full_name == github.repository";

fn workflows() -> Vec<(PathBuf, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/workflows");
    let mut found: Vec<(PathBuf, String)> = fs::read_dir(&dir)
        .expect("the workflows folder")
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext == "yml" || ext == "yaml")
        })
        .map(|path| {
            let text = fs::read_to_string(&path).unwrap();
            (path, text)
        })
        .collect();
    found.sort();
    found
}

/// The workflow's `on:` block names `pull_request` (or `pull_request_target`).
fn runs_on_pull_requests(text: &str) -> bool {
    let mut in_on = false;
    for line in text.lines() {
        if line.starts_with("on:") {
            in_on = true;
            continue;
        }
        if in_on && !line.starts_with(' ') && !line.trim().is_empty() && !line.starts_with('#') {
            in_on = false;
        }
        if in_on && line.trim_start().starts_with("pull_request") {
            return true;
        }
    }
    false
}

/// A `runs-on` that reads a repository variable or an input may land on a self-hosted runner.
fn may_pick_self_hosted(runs_on: &str) -> bool {
    runs_on.contains("vars.") || runs_on.contains("inputs.") || runs_on.contains("self-hosted")
}

#[test]
fn a_fork_never_reaches_a_self_hosted_runner() {
    let all = workflows();
    assert!(!all.is_empty(), "no workflow read");
    for (path, text) in all {
        if !runs_on_pull_requests(&text) {
            continue;
        }
        for line in text.lines() {
            let line = line.trim_start();
            let Some(runs_on) = line.strip_prefix("runs-on:") else {
                continue;
            };
            if may_pick_self_hosted(runs_on) {
                assert!(
                    runs_on.contains(SAME_REPOSITORY),
                    "{}: {line}",
                    path.display()
                );
            }
        }
    }
}

#[test]
fn the_rule_reads_the_on_block() {
    let guarded =
        "on:\n  pull_request:\njobs:\n  a:\n    runs-on: ${{ vars.X || 'ubuntu-latest' }}\n";
    assert!(runs_on_pull_requests(guarded));
    let push_only = "on:\n  push:\n    branches: [main]\njobs:\n  a:\n    runs-on: x\n";
    assert!(!runs_on_pull_requests(push_only));
    assert!(may_pick_self_hosted(
        " ${{ vars.CI_RUNNER || 'ubuntu-latest' }}"
    ));
    assert!(!may_pick_self_hosted(" macos-15"));
}
