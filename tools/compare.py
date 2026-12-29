"""Black-box comparisons. The external executable is never loaded by ACL."""
import argparse
from collections import Counter
import hashlib
import json
import math
from pathlib import Path
import subprocess
import tempfile

from verify import MANIFEST, inputs, same


def inspect(binary, root, path, pose, *, partup=False):
    args = [binary, "info", path, "--json"]
    if pose:
        args += ["--pose", pose]
    run = subprocess.run(args, cwd=root, capture_output=True, text=True, timeout=180)
    # PartUp 0.2.23 info emits bare metrics and sends model errors to stderr.
    if partup and run.returncode == 1 and run.stderr.startswith("error:"):
        return {"error": run.stderr.splitlines()[0]}
    payload = json.loads(run.stdout or run.stderr)
    if run.returncode != 0:
        if payload.get("ok") is not False or run.returncode < 0:
            raise ValueError(f"unexpected status {run.returncode} from {binary}")
        errors = payload.get("errors") or [payload["error"]]
        return {"error": " / ".join(e["message"] for e in errors)}
    size = payload.get("size_mm", payload.get("dimensions_mm"))
    if (not payload.get("ok", partup) or not size or len(size) != 3 or payload["solids"] < 1
            or not all(math.isfinite(x) and x > 0 for x in [*size, payload["volume_mm3"]])):
        raise ValueError(f"bad metrics from {binary}")
    return {"size_mm": size, "volume_mm3": payload["volume_mm3"],
            "solids": payload["solids"], "frames": payload.get("details", {}).get("frames")}


def compare(a, b):
    if "error" in a or "error" in b:
        if "error" in a and "error" in b:
            return "both_rejected"
        return "reference_only" if "error" in a else "acl_only"
    if not same(a, b):
        return "geometry_difference"
    if b["frames"] is not None:
        left, right = a["frames"], b["frames"]
        if left.keys() != right.keys():
            return "frame_difference"
        for name, frame in left.items():
            for axis in ("origin_mm", "x", "z"):
                if math.dist(frame[axis], right[name][axis]) > 1e-5:
                    return "frame_difference"
    return "match"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--acl", type=Path, default=Path("target/release/acl"))
    oracle = parser.add_mutually_exclusive_group(required=True)
    oracle.add_argument("--partup", type=Path, help="standalone PartUp executable")
    oracle.add_argument("--legacy", type=Path, help="previous ACL executable with PartUp")
    parser.add_argument("--report", type=Path, required=True)
    opts = parser.parse_args()
    acl = opts.acl.resolve(strict=True)
    other = (opts.partup or opts.legacy).resolve(strict=True)
    def digest(path):
        return hashlib.sha256(path.read_bytes()).hexdigest()

    if digest(acl) == digest(other):
        parser.error("the executables must be different")
    cases = json.loads(MANIFEST.read_text())
    inputs(opts.root, cases, False)
    results = []
    with tempfile.TemporaryDirectory() as temp:
        # Both compilers get identical bytes and names, including siblings.
        for case in cases:
            dest = Path(temp) / case["path"].removesuffix(".txt")
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes((opts.root / case["path"]).read_bytes())
        for case in cases:
            path = case["path"].removesuffix(".txt")
            poses = [None]
            if opts.legacy and case.get("pose"):
                poses.append(case["pose"])
            for pose in poses:
                row = {"path": case["path"], "sha256": case["sha256"], "pose": pose}
                try:
                    a = inspect(acl, temp, path, pose)
                    b = inspect(other, temp, path, pose, partup=bool(opts.partup))
                    row.update(acl=a, reference=b, outcome=compare(a, b))
                except (ValueError, KeyError, TypeError, subprocess.TimeoutExpired) as exc:
                    row.update(error=str(exc), outcome="tool_error")
                if row["outcome"] != "match":
                    print(path, row["outcome"], flush=True)
                results.append(row)
    counts = Counter(row["outcome"] for row in results)
    print(dict(counts))
    report = {"acl_sha256": digest(acl), "reference_sha256": digest(other),
              "reference": "partup" if opts.partup else "legacy_acl",
              "counts": counts, "cases": results}
    opts.report.write_text(json.dumps(report, indent=2) + "\n")
    if counts["match"] != len(results):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
