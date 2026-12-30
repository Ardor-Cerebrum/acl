use crate::{Command, Result, ensure, execute, fs};
use anyhow::Context;
use semver::{BuildMetadata, Prerelease, Version};

fn git(args: &[&str]) -> Result<String> {
    let (ok, output) = execute(Command::new("git").args(args))?;
    ensure!(ok, "git {args:?} failed: {output}");
    Ok(output.trim_end().to_owned())
}

// Keep the proposal advisory. In particular, old commits need not follow a convention.
fn proposal(previous: &Version, log: &str) -> Option<Version> {
    if log.is_empty() {
        return None;
    }
    let mut feature = false;
    let mut breaking = false;
    for commit in log.split_terminator('\0') {
        if let Some((kind, _)) = commit.lines().next().unwrap_or_default().split_once(':') {
            feature |= kind == "feat" || kind.starts_with("feat(");
            breaking |= kind.ends_with('!');
        }
        breaking |= commit.lines().any(|s| s.starts_with("BREAKING CHANGE:"));
    }
    let (major, minor, patch) = (previous.major, previous.minor, previous.patch);
    Some(if breaking && major > 0 {
        Version::new(major + 1, 0, 0)
    } else if feature || breaking {
        Version::new(major, minor + 1, 0)
    } else {
        Version::new(major, minor, patch + 1)
    })
}

pub fn run(prepare: Option<Version>, build: Option<Prerelease>) -> Result<()> {
    let tag = git(&[
        "describe",
        "--tags",
        "--abbrev=0",
        "--match",
        "v[0-9]*",
        "--exclude",
        "*-*",
    ])?;
    let previous = Version::parse(&tag[1..])?;
    let log = git(&[
        "log",
        "--no-merges",
        "--reverse",
        "-z",
        "--format=%B",
        &format!("{tag}..HEAD"),
        "--",
        "Cargo.toml",
        "Cargo.lock",
        "src",
        "vendor",
        "examples",
        "skills",
        "tools/install.sh",
    ])?;
    let suggested = proposal(&previous, &log);
    let manifest = fs::read_to_string("Cargo.toml")?;
    let current = manifest
        .lines()
        .find_map(|line| line.strip_prefix("version = \""))
        .and_then(|s| s.strip_suffix('"'))
        .context("missing package version")?;
    let current = Version::parse(current)?;

    if let Some(label) = build {
        ensure!(!label.is_empty(), "a build label is required");
        let mut version = if current > previous {
            current
        } else {
            suggested
                .unwrap_or_else(|| Version::new(previous.major, previous.minor, previous.patch + 1))
        };
        version.pre = label;
        version.build =
            BuildMetadata::new(&format!("g{}", git(&["rev-parse", "--short=12", "HEAD"])?))?;
        println!("{version}");
        return Ok(());
    }

    let Some(suggested) = suggested else {
        ensure!(prepare.is_none(), "no compiler changes since {tag}");
        println!("No compiler changes since {tag}. No release proposed.");
        return Ok(());
    };
    let version = prepare.as_ref().unwrap_or(&suggested);
    ensure!(
        version > &previous && version.pre.is_empty() && version.build.is_empty(),
        "select a stable version newer than {tag}"
    );
    let mut notes = format!("## ACL {version}\n\n");
    for subject in log.split_terminator('\0').filter_map(|s| s.lines().next()) {
        notes.push_str(&format!("- {subject}\n"));
    }
    if prepare.is_some() {
        ensure!(current == previous, "Cargo.toml already differs from {tag}");
        write_release(&manifest, &current, version, &notes)?;
    }
    print!("{notes}");
    Ok(())
}

fn write_release(manifest: &str, current: &Version, version: &Version, notes: &str) -> Result<()> {
    ensure!(
        git(&["status", "--porcelain"])?.is_empty(),
        "start from a clean working tree"
    );
    let path = format!("docs/releases/v{version}.md");
    fs::create_dir_all("docs/releases")?;
    let draft = tempfile::NamedTempFile::new_in("docs/releases")?;
    fs::write(draft.path(), notes)?;
    let lock = fs::read("Cargo.lock")?;
    let updated = manifest.replacen(
        &format!("version = \"{current}\""),
        &format!("version = \"{version}\""),
        1,
    );
    fs::write("Cargo.toml", updated)?;
    let update = || -> Result<()> {
        let (ok, message) =
            execute(Command::new("cargo").args(["update", "-p", "ardor-cad-language"]))?;
        ensure!(ok, "{message}");
        draft.persist_noclobber(path)?;
        Ok(())
    };
    if let Err(error) = update() {
        fs::write("Cargo.toml", manifest)?;
        fs::write("Cargo.lock", lock)?;
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_policy() {
        let base = Version::new(0, 1, 3);
        assert_eq!(proposal(&base, ""), None);
        assert_eq!(proposal(&base, "fix: bounds"), Some(Version::new(0, 1, 4)));
        for log in [
            "fix: bounds\0feat(scene): poses\0",
            "fix!: frames",
            "refactor: axis\n\nBREAKING CHANGE: direction",
        ] {
            assert_eq!(proposal(&base, log), Some(Version::new(0, 2, 0)));
        }
    }
}
