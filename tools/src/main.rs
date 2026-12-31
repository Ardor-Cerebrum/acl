//! Development and release commands. Kept outside the compiler's dependency graph.
#![forbid(unsafe_code)]

mod cases;
mod compare;
mod font;
mod mesh;
mod package;
mod release;
mod verify;

use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Seek},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use wait_timeout::ChildExt;

#[derive(Parser)]
#[command(
    name = "cargo xtask",
    about = "Build release archives and check real ACL models"
)]
struct Cli {
    /// Use a specific compiler binary.
    #[arg(long, global = true)]
    acl: Option<PathBuf>,
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Preview a release, prepare a review branch, or identify a development build.
    Release {
        /// Write a release or prerelease version and draft notes in a clean worktree.
        #[arg(long)]
        prepare: Option<semver::Version>,
        /// Print a prerelease version for this checkout, e.g. --build pr.42.
        #[arg(long, conflicts_with = "prepare")]
        build: Option<semver::Prerelease>,
    },
    /// Build a native ZIP and test the installed CLI and agent skill.
    Package {
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Check exports, optionally with an independent STEP reader.
    Verify(verify::Options),
    /// Compare the original 111 files with a standalone PartUp binary.
    Compare {
        root: PathBuf,
        #[arg(long)]
        partup: PathBuf,
        #[arg(long)]
        report: PathBuf,
    },
    /// Confirm recorded mesh intersections in an existing project corpus.
    Witnesses { root: PathBuf },
    /// Rebuild the embedded ASCII outlines from DejaVu Sans TrueType files.
    Font {
        directory: PathBuf,
        #[arg(long, default_value = "src/mechanics/compiler/kernel")]
        out: PathBuf,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let target =
        env::var_os("CARGO_TARGET_DIR").map_or_else(|| PathBuf::from("target"), PathBuf::from);
    let compiler = || {
        cli.acl
            .unwrap_or_else(|| target.join("release/acl"))
            .canonicalize()
            .context("build ACL with cargo build --release --locked or pass --acl")
    };
    match cli.task {
        Task::Release { prepare, build } => release::run(prepare, build),
        Task::Package { out } => {
            package::run(&compiler()?, &out.unwrap_or_else(|| target.join("dist")))
        }
        Task::Verify(opts) => verify::run(&compiler()?, opts),
        Task::Compare {
            root,
            partup,
            report,
        } => compare::run(&compiler()?, &root, &partup.canonicalize()?, &report),
        Task::Witnesses { root } => mesh::run(&root),
        Task::Font { directory, out } => font::run(&directory, &out),
    }
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn save(path: &Path, value: &Value) -> Result<()> {
    let mut file = fs::File::create_new(path)
        .with_context(|| format!("choose a fresh report path: {}", path.display()))?;
    serde_json::to_writer_pretty(&mut file, value)?;
    Ok(())
}

// Some STEP reports exceed a pipe buffer. Spool both streams before waiting
// so a child cannot deadlock its timeout while the parent is reading stdout.
fn execute(cmd: &mut Command) -> Result<(bool, String)> {
    let mut stdout = tempfile::tempfile()?;
    let mut stderr = tempfile::tempfile()?;
    let mut child = cmd
        .stdout(stdout.try_clone()?)
        .stderr(stderr.try_clone()?)
        .spawn()
        .with_context(|| format!("launch {cmd:?}"))?;
    let Some(status) = child.wait_timeout(Duration::from_secs(480))? else {
        let _ = child.kill();
        child.wait()?;
        bail!("command timed out: {cmd:?}");
    };
    let stream = if status.success() {
        &mut stdout
    } else {
        &mut stderr
    };
    stream.rewind()?;
    let mut text = String::new();
    stream.read_to_string(&mut text)?;
    ensure!(
        status.success() || status.code() == Some(1),
        "{cmd:?} exited with {status}: {text}"
    );
    Ok((status.success(), text))
}

fn json_output(cmd: &mut Command) -> Result<Value> {
    let (ok, text) = execute(cmd)?;
    ensure!(ok, "{cmd:?} failed: {text}");
    let value: Value =
        serde_json::from_str(&text).with_context(|| format!("invalid JSON from {cmd:?}"))?;
    ensure!(value["ok"] == true, "failed check: {value}");
    Ok(value)
}
