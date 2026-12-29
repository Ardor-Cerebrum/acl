"""Check complete source directories independently of the original 111-file corpus."""
import argparse
import copy
import csv
import hashlib
import json
import math
from pathlib import Path
import subprocess

from verify import inputs, verify

MANIFEST = Path(__file__).with_name("partdown3-projects.json")
SOURCES = (".part", ".part.txt", ".asm", ".asm.txt")


def entries(groups):
    records = []
    for index, project in enumerate(json.loads(MANIFEST.read_text())):
        if groups and index not in groups:
            continue
        base = "https://github.com/{repository}/blob/{revision}/".format(**project)
        for local, (path, digest) in project["files"].items():
            record = dict(group=index, path=f"{index}/{local}", sha256=digest, url=base + path)
            if local.endswith(".step"):
                source = project.get("reference_sources", {}).get(local, local.removesuffix(".step") + ".part")
                if source not in project["files"]:
                    raise ValueError(f"missing reference source {source}")
                record["source"] = f"{index}/{source}"
            records.append(record)
    return records


def tables(root, records):
    """Numeric pilots have either the input SHA or the case ID as their key."""
    result = {}
    for record in records:
        if not record["path"].endswith(".csv"):
            continue
        with (root / record["path"]).open() as src:
            for row in csv.DictReader(src):
                if not row.get("volume"):
                    continue
                key = row.get("source_sha256") or row["id"]
                value = dict(volume_mm3=float(row.get("expected_volume") or row["volume"]),
                             source=record["url"])
                if all(row.get(axis) for axis in "xyz"):
                    value["center_mm"] = [float(row[axis]) for axis in "xyz"]
                result[key] = value
    return result


def check(opts, record, target):
    if opts.mode == "info":
        p = subprocess.run([opts.acl.resolve(), "info", opts.root / record["path"], "--json"],
                           capture_output=True, timeout=480)
        if p.returncode:
            return dict(ok=False, error=json.loads(p.stderr)["error"])
        data = json.loads(p.stdout)
        return dict(ok=data["ok"], solids=data["solids"], volume_mm3=data["volume_mm3"],
                    size_mm=data["size_mm"], warnings=data["details"]["warnings"])
    result = {"ok": True}
    for fmt in ("step", "stl"):
        params = copy.copy(opts)
        params.format = fmt
        params.occt = opts.mode == "readback" and fmt == "step"
        exported = verify(params, record)
        result[fmt] = exported
        if not exported["export"]:
            result.update(ok=False, error=exported["error"])
            break
        if exported.get("matched") is False or exported.get("agrees") is False:
            result["ok"] = False
        if exported.get("components", {}).get("agrees") is False:
            result.update(ok=False, error=dict(message="assembly component mismatch"))
        if params.occt and target:
            m = exported["occt"]
            passed = math.isclose(m["volume_mm3"], target["volume_mm3"], rel_tol=1e-5, abs_tol=1e-5)
            if "center_mm" in target:
                passed &= math.dist(m["center_mm"], target["center_mm"]) < 0.001
            result["control"] = {**target, "agrees": passed}
            result["ok"] &= passed
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--acl", type=Path, default=Path("target/release/acl"))
    parser.add_argument("--fetch", action="store_true")
    parser.add_argument("--group", type=int, action="append", choices=range(len(json.loads(MANIFEST.read_text()))))
    parser.add_argument("--case", action="append", help="restrict evaluation to one manifest path, repeatable")
    parser.add_argument("--mode", choices=("info", "exports", "readback"), default="info")
    parser.add_argument("--report", type=Path, required=True)
    parser.add_argument("--integration", choices=("kronrod", "gauss"), default="kronrod",
                        help="Open Cascade volume integration method for STEP readback")
    opts = parser.parse_args()
    records = entries(opts.group)
    inputs(opts.root, records, opts.fetch)
    numeric = tables(opts.root, records)
    opts.references = opts.root
    opts.refs = {r["source"]: r for r in records if "source" in r}
    if opts.mode == "readback":
        import OCP
        print("Open Cascade", OCP.__version__, flush=True)
    cases = [r for r in records if r["path"].endswith(SOURCES)]
    if len({r["sha256"] for r in cases}) != len(cases):
        raise ValueError("duplicate source in project manifest")
    if opts.case:
        missing = set(opts.case) - {r["path"] for r in cases}
        if missing:
            parser.error(f"case not in selected groups: {sorted(missing)}")
        cases = [r for r in cases if r["path"] in opts.case]
    report = dict(acl_sha256=hashlib.sha256(opts.acl.read_bytes()).hexdigest(),
                  mode=opts.mode, cases=[])
    for r in cases:
        if not (opts.root / r["path"]).read_bytes().strip().startswith(b"partdown 3"):
            raise ValueError(r["path"])
        target = numeric.get(r["sha256"]) or numeric.get(Path(r["path"]).stem)
        try:
            outcome = check(opts, r, target)
        except (ValueError, RuntimeError, subprocess.TimeoutExpired) as err:
            outcome = dict(ok=False, error=dict(message=str(err)))
        report["cases"].append({**r, **outcome})
        message = str(outcome.get("error", {}).get("message", "mismatch"))
        print(r["path"], "ok" if outcome["ok"] else message[:180], flush=True)
    opts.report.write_text(json.dumps(report, indent=2) + "\n")
    passed = sum(int(r["ok"]) for r in report["cases"])
    print(passed, "passed of", len(cases))
    if passed != len(cases):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
