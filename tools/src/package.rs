use crate::{Command, Path, PathBuf, Result, Value, ensure, fs, json_output};
use anyhow::Context;
use std::{
    collections::{BTreeMap, BTreeSet},
    env::consts,
    fs::File,
    io,
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

fn add(zip: &mut ZipWriter<File>, file: &Path, name: &Path) -> Result<()> {
    let mode = if name == Path::new("bin/acl") {
        0o755
    } else {
        0o644
    };
    zip.start_file(
        name.to_str().context("non-UTF8 archive path")?,
        SimpleFileOptions::default().unix_permissions(mode),
    )?;
    io::copy(
        &mut File::open(file).with_context(|| file.display().to_string())?,
        zip,
    )?;
    Ok(())
}

fn files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = fs::read_dir(dir)?
        .map(|e| e.map(|e| e.path()))
        .collect::<io::Result<Vec<_>>>()?;
    paths.sort();
    Ok(paths)
}

fn include(zip: &mut ZipWriter<File>, dir: &Path, extensions: &[&str]) -> Result<()> {
    for path in files(dir)? {
        if path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            include(zip, &path, extensions)?;
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| extensions.contains(&e))
        {
            add(zip, &path, &path)?;
        }
    }
    Ok(())
}

// Resolve only the native compiler graph. The release tools have their own manifest.
fn notices(zip: &mut ZipWriter<File>) -> Result<()> {
    let host = String::from_utf8(Command::new("rustc").arg("-vV").output()?.stdout)?;
    let host = host
        .lines()
        .find_map(|s| s.strip_prefix("host: "))
        .context("missing Rust host")?;
    let meta = Command::new("cargo")
        .args([
            "metadata",
            "--locked",
            "--format-version",
            "1",
            "--filter-platform",
            host,
        ])
        .output()?;
    ensure!(
        meta.status.success(),
        "{}",
        String::from_utf8_lossy(&meta.stderr)
    );
    let meta: Value = serde_json::from_slice(&meta.stdout)?;
    let graph = &meta["resolve"];
    let mut deps = BTreeMap::new();
    for node in graph["nodes"].as_array().context("missing Cargo graph")? {
        let id = node["id"].as_str().context("missing package id")?;
        deps.insert(id, node["deps"].as_array().context("missing dependencies")?);
    }
    let mut todo = vec![graph["root"].as_str().context("missing ACL package")?];
    let mut ids = BTreeSet::new();
    while let Some(id) = todo.pop() {
        if !ids.insert(id) {
            continue;
        }
        for dep in *deps.get(id).context("missing node")? {
            if dep["dep_kinds"]
                .as_array()
                .context("missing dependency kinds")?
                .iter()
                .any(|k| k["kind"] != "dev")
            {
                todo.push(dep["pkg"].as_str().context("missing dependency id")?);
            }
        }
    }
    for pkg in meta["packages"].as_array().context("missing packages")? {
        if pkg["source"].is_null()
            || !ids.contains(pkg["id"].as_str().context("missing package id")?)
        {
            continue;
        }
        let dir = Path::new(
            pkg["manifest_path"]
                .as_str()
                .context("missing package path")?,
        )
        .parent()
        .context("missing package directory")?;
        let target = Path::new("notices").join(dir.file_name().context("missing package name")?);
        let mut found = false;
        for path in files(dir)? {
            let name = path.file_name().unwrap();
            if name.to_string_lossy().starts_with("LICENSE") && path.is_file() {
                add(zip, &path, &target.join(name))?;
                found = true;
            }
        }
        ensure!(found, "missing notices in {}", dir.display());
    }
    Ok(())
}

fn smoke(bundle: &Path) -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    ZipArchive::new(File::open(bundle)?)?.extract(root)?;
    let home = root.join("home");
    let codex = home.join(".codex");
    let binary = home.join(".local/bin/acl");
    let install = |dest: &Path| {
        Command::new("sh")
            .args(["install.sh", "--skill"])
            .current_dir(root)
            .env("HOME", &home)
            .env("CODEX_HOME", dest)
            .output()
    };
    let failed = install(&root.join("bin/acl"))?;
    ensure!(
        !failed.status.success() && !binary.exists(),
        "blocked skill path must allow a retry"
    );
    let installed = install(&codex)?;
    ensure!(
        installed.status.success(),
        "{}",
        String::from_utf8_lossy(&installed.stderr)
    );
    let skill = codex.join("skills/ardor-acl");
    ensure!(
        skill.join("agents/openai.yaml").is_file(),
        "missing agent metadata"
    );
    let text = fs::read_to_string(skill.join("SKILL.md"))?;
    let (_, block) = text
        .split_once("```sh\n")
        .context("missing skill walkthrough")?;
    let (block, _) = block
        .split_once("```")
        .context("unterminated walkthrough")?;
    for line in block
        .lines()
        .chain(["acl build examples/slider/main.asm --pose raised --strict --json -o raised.stl"])
    {
        let args = shlex::split(line).context("invalid skill command")?;
        ensure!(
            args.first().is_some_and(|s| s == "acl") && args.iter().any(|s| s == "--json"),
            "unexpected command: {line}"
        );
        json_output(
            Command::new(&binary)
                .current_dir(root)
                .env("HOME", &home)
                .env("CODEX_HOME", &codex)
                .args(&args[1..]),
        )?;
        if let Some(pair) = args.windows(2).find(|p| p[0] == "-o") {
            ensure!(
                root.join(&pair[1]).metadata()?.len() > 0,
                "empty export: {line}"
            );
        }
    }
    Ok(())
}

pub fn run(acl: &Path, out: &Path) -> Result<()> {
    let version = json_output(Command::new(acl).args(["--version", "--json"]))?;
    let version =
        semver::Version::parse(version["version"].as_str().context("missing CLI version")?)?;
    let arch = match (consts::OS, consts::ARCH) {
        ("macos", "aarch64") => "arm64",
        (_, arch) => arch,
    };
    let name = format!("ACL-{version}-{}-{arch}.zip", consts::OS);
    fs::create_dir_all(out)?;
    let temp = tempfile::tempdir_in(out)?;
    let bundle = temp.path().join(&name);
    let mut zip = ZipWriter::new(File::create(&bundle)?);
    add(&mut zip, acl, Path::new("bin/acl"))?;
    add(
        &mut zip,
        Path::new("tools/install.sh"),
        Path::new("install.sh"),
    )?;
    for name in [
        "LICENSE",
        "README.md",
        "vendor/springrep/LICENSE-APACHE",
        "vendor/springrep/LICENSE-MIT",
        "vendor/springrep/UPSTREAM.md",
    ] {
        add(&mut zip, Path::new(name), Path::new(name))?;
    }
    include(&mut zip, Path::new("examples"), &["acl", "asm", "part"])?;
    include(&mut zip, Path::new("docs"), &["md", "txt", "ebnf"])?;
    include(&mut zip, Path::new("skills/ardor-acl"), &["md", "yaml"])?;
    notices(&mut zip)?;
    zip.finish()?;
    smoke(&bundle)?;
    let dest = out.join(name);
    fs::rename(bundle, &dest)?;
    println!("{}", dest.display());
    Ok(())
}
