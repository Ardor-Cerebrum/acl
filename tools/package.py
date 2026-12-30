"""Bundle a native full build and exercise its installed CLI and skill."""
import argparse
import json
import os
from pathlib import Path
import platform
import shlex
import subprocess
import tempfile
import zipfile


def read(*args):
    return subprocess.check_output(args, text=True).strip()


def notices(archive):
    host = next(s.split()[1] for s in read("rustc", "-vV").splitlines() if s.startswith("host:"))
    meta = json.loads(read("cargo", "metadata", "--locked", "--format-version", "1",
                           "--filter-platform", host))
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    pending = {meta["resolve"]["root"]}
    seen = set()
    while pending:
        key = pending.pop()
        if key in seen:
            continue
        seen.add(key)
        for dep in nodes[key]["deps"]:
            if any(k["kind"] != "dev" for k in dep["dep_kinds"]):
                pending.add(dep["pkg"])
    for key in sorted(seen):
        package = packages[key]
        if not package["source"]:
            continue
        folder = Path(package["manifest_path"]).parent
        licenses = sorted(folder.glob("LICENSE*"))
        if not licenses:
            raise ValueError(f"missing notices for {folder.name}")
        for license_file in licenses:
            archive.write(license_file, f"notices/{folder.name}/{license_file.name}")


def smoke_test(bundle):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        subprocess.run(["unzip", "-q", bundle, "-d", root], check=True)
        if (root / "LICENSE").read_bytes() != Path("LICENSE").read_bytes():
            raise ValueError("archive license differs from the ACL license")
        home = root / "home"
        codex = home / ".codex"
        env = dict(os.environ, HOME=str(home), CODEX_HOME=str(codex))
        binary = home / ".local/bin/acl"
        install = ["sh", "install.sh", "--skill"]
        blocked = dict(env, CODEX_HOME=str(root / "LICENSE"))
        failed = subprocess.run(install, cwd=root, env=blocked, capture_output=True)
        if not failed.returncode or binary.exists():
            raise ValueError("an invalid skill path should stop installation before writing the CLI")
        subprocess.run(install, cwd=root, env=env, check=True)
        skill = codex / "skills/ardor-acl/SKILL.md"
        if not (skill.parent / "agents/openai.yaml").is_file():
            raise ValueError("missing agent metadata")
        commands = skill.read_text().split("```sh\n", 1)[1].split("```", 1)[0]
        for command in ["acl modules --json", "acl guide mechanics --json",
                        "acl guide electronics --json", *commands.splitlines(),
                        "acl build examples/slider/main.asm --pose raised --strict --json -o raised.stl"]:
            program, *args = shlex.split(command)
            if program != "acl" or "--json" not in args:
                raise ValueError(command)
            report = json.loads(subprocess.check_output([binary, *args], cwd=root, env=env))
            if not report["ok"]:
                raise ValueError(report)
            if "-o" in args and not (root / args[args.index("-o") + 1]).stat().st_size:
                raise ValueError(command)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--acl", type=Path, default=Path("target/release/acl"))
    parser.add_argument("--out", type=Path, default=Path("target/dist"))
    args = parser.parse_args()
    version = json.loads(read(args.acl.resolve(), "--version", "--json"))["version"]
    system = {"Darwin": "macos", "Linux": "linux"}[platform.system()]
    args.out.mkdir(parents=True, exist_ok=True)
    path = args.out / f"ACL-{version}-{system}-{platform.machine()}.zip"
    with tempfile.TemporaryDirectory(dir=args.out) as tmp:
        bundle = Path(tmp) / path.name
        with zipfile.ZipFile(bundle, "x", zipfile.ZIP_DEFLATED) as archive:
            archive.write(args.acl, "bin/acl")
            archive.write("tools/install.sh", "install.sh")
            archive.write("LICENSE")
            archive.write("README.md")
            for folder, extensions in [("examples", {".acl", ".asm", ".part"}),
                                       ("docs", {".md", ".txt"}),
                                       ("skills/ardor-acl", {".md", ".yaml"})]:
                for file in sorted(Path(folder).rglob("*")):
                    if file.suffix in extensions and file.is_file():
                        archive.write(file)
            for name in ("LICENSE-APACHE", "LICENSE-MIT", "UPSTREAM.md"):
                archive.write(Path("vendor/springrep") / name)
            notices(archive)
        smoke_test(bundle)
        bundle.replace(path)
    print(path)


if __name__ == "__main__":
    main()
