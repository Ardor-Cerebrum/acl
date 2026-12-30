"""File-based compatibility checks. Library and CLI remain Rust-only."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import subprocess
import struct
import tempfile
import urllib.request

MANIFEST = Path(__file__).with_name("partdown3.json")


def inputs(root, cases, fetch):
    for entry in cases:
        path = root / entry["path"]
        if not path.resolve().is_relative_to(root.resolve()):
            raise ValueError(path)
        if not path.exists() and fetch:
            url = entry["url"].replace("https://github.com/", "https://raw.githubusercontent.com/").replace("/blob/", "/")
            if not url.startswith("https://raw.githubusercontent.com/"):
                raise ValueError(url)
            with urllib.request.urlopen(url, timeout=30) as response:
                contents = response.read(16 * 1024 * 1024 + 1)
            if hashlib.sha256(contents).hexdigest() != entry["sha256"]:
                raise ValueError(f"unexpected content for {path}")
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(contents)
        if not path.exists() or hashlib.sha256(path.read_bytes()).hexdigest() != entry["sha256"]:
            raise ValueError(f"missing or changed input {path}")


def measure(path, *, integration="kronrod"):
    from OCP.BRepCheck import BRepCheck_Analyzer
    from OCP.IFSelect import IFSelect_RetDone
    from OCP.STEPControl import STEPControl_Reader
    from OCP.TopAbs import TopAbs_SOLID
    from OCP.TopExp import TopExp_Explorer

    reader = STEPControl_Reader()
    if reader.ReadFile(str(path)) != IFSelect_RetDone or reader.TransferRoots() == 0:
        raise ValueError("Open Cascade could not read STEP")
    shape = reader.OneShape()
    explorer = TopExp_Explorer(shape, TopAbs_SOLID)
    bodies = []
    while explorer.More():
        bodies.append(properties(explorer.Current(), integration))
        explorer.Next()
    return {**properties(shape, integration), "integration": integration, "solids": len(bodies), "bodies": bodies,
            "valid": BRepCheck_Analyzer(shape).IsValid()}


def properties(shape, integration="kronrod"):
    from OCP.Bnd import Bnd_Box
    from OCP.BRepBndLib import BRepBndLib
    from OCP.BRepGProp import BRepGProp
    from OCP.GProp import GProp_GProps

    box = Bnd_Box()
    BRepBndLib.AddOptimal_s(shape, box)
    props = GProp_GProps()
    # Integrate both volume and first moments over knot spans. Without
    # CGFlag, CentreOfMass can return the reference point of the integration.
    if integration == "gauss":
        # For complex trimmed splines, subdividing every knot span can
        # dominate the run time. Keep the same target and error check.
        error = BRepGProp.VolumeProperties_s(shape, props, 1e-7)
    else:
        error = BRepGProp.VolumePropertiesGK_s(shape, props, 1e-7, False, True, True)
    if not 0 <= error < 0.0001:
        raise ValueError(f"volume integration failed ({error})")
    return {
        "size_mm": [b - a for a, b in zip(box.CornerMin().Coord(), box.CornerMax().Coord())],
        "volume_mm3": props.Mass(),
        "center_mm": props.CentreOfMass().Coord(),
    }


def same(a, b):
    return (a.get("valid", True) and b.get("valid", True)
            and a.get("solids", 1) == b.get("solids", 1)
            and math.isclose(a["volume_mm3"], b["volume_mm3"],
                             rel_tol=0.001, abs_tol=0.001)
            and all(abs(x-y) <= 0.05 for x, y in zip(a["size_mm"], b["size_mm"])))


def compare_bodies(model, reference):
    """Pair assembly solids by nearest centroid only when the pairing is unambiguous."""
    actual, expected = model["bodies"], reference["bodies"]
    if len(actual) != len(expected) or not actual:
        return {"agrees": False, "error": "different or empty solid counts"}
    used = set()
    pairs = []
    for i, body in enumerate(actual):
        distances = [math.dist(body["center_mm"], ref["center_mm"]) for ref in expected]
        distance = min(distances)
        j = distances.index(distance)
        if j in used or distances.count(distance) != 1:
            return {"agrees": False, "error": "ambiguous centroid pairing"}
        used.add(j)
        pairs.append(dict(model=i, reference=j, center_error_mm=distance,
                          agrees=same(body, expected[j])))
    return {"agrees": all(p["agrees"] for p in pairs), "pairs": pairs}


def stl_volume(path):
    def tetrahedron(t):
        _, _, _, x, y, z, a, b, c, i, j, k, _ = t
        return (x*(b*k-j*c)+y*(i*c-k*a)+z*(a*j-i*b))/6
    with path.open("rb") as f:
        f.seek(80)
        count, = struct.unpack("<I", f.read(4))
        if not count or path.stat().st_size != 84+count*50:
            raise ValueError("invalid STL length")
        return math.fsum(tetrahedron(v) for v in struct.iter_unpack("<12fH", f.read()))


def verify(opts, entry, pose=None, *, overrides=None, inspect_step=None):
    src = opts.root / entry["path"]
    with tempfile.TemporaryDirectory() as d:
        out = Path(d) / ("model." + opts.format)
        args = [opts.acl.resolve(), "build", src, "--json", "-o", out]
        if pose:
            args.extend(["--pose", pose])
        for key, value in (overrides or {}).items():
            args.extend(["--set", f"{key}={value}"])
        p = subprocess.run(args, capture_output=True, text=True, timeout=480)
        if p.returncode:
            if out.exists():
                raise ValueError("failed check left an output file")
            return {"export": False, "error": json.loads(p.stderr)["error"]}
        data = json.loads(p.stdout)
        result = {"export": True, "bytes": out.stat().st_size,
                  "warnings": data["details"]["warnings"],
                  "diagnostics": data["details"].get("diagnostics", []),
                  **{k: data[k] for k in ("title", "solids", "volume_mm3", "size_mm")}}
        if opts.format == "stl":
            volume = stl_volume(out)
            result["stl_volume_mm3"] = volume
            result["matched"] = math.isclose(volume, data["volume_mm3"], rel_tol=0.01)
        elif opts.occt:
            check = measure(out, integration=opts.integration)
            result.update(occt=check, matched=same(check, result))
            if inspect_step:
                result.update(inspect_step(out))
            if pose is None and not overrides and entry["path"] in opts.refs:
                ref = opts.refs[entry["path"]]
                original = measure(opts.references / ref["path"], integration=opts.integration)
                result.update(reference={**ref, **original}, agrees=same(original, check),
                              reference_center_error_mm=math.dist(original["center_mm"], check["center_mm"]))
                if data["details"]["assembly"]:
                    result["components"] = compare_bodies(check, original)
        return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, help="directory of pinned inputs or ACL examples")
    parser.add_argument("--examples", action="store_true", help="verify the local examples without downloads")
    parser.add_argument("--acl", type=Path, default=Path("target/release/acl"))
    parser.add_argument("--fetch", action="store_true", help="download missing public inputs")
    parser.add_argument("--occt", action="store_true", help="independently read STEP with Open Cascade")
    parser.add_argument("--references", type=Path, help="directory for published STEP comparisons")
    parser.add_argument("--format", choices=["step", "stl"], default="step")
    parser.add_argument("--report", type=Path)
    parser.add_argument("--group", choices=["baseline", "dependency", "extended", "additional"])
    parser.add_argument("--integration", choices=("kronrod", "gauss"), default="kronrod",
                        help="Open Cascade volume integration method for STEP readback")
    opts = parser.parse_args()
    if opts.references:
        opts.occt = True
    if opts.occt:
        if opts.format != "step":
            parser.error("Open Cascade comparison requires STEP")
        import OCP
        print("Open Cascade", OCP.__version__)
    if opts.examples:
        if opts.fetch or opts.references or opts.group:
            parser.error("local examples do not use the public manifest")
        poses = {"slider/main.asm": "raised", "pcb-fit/main.acl": "open"}
        cases = []
        for path in sorted(opts.root.rglob("*")):
            if path.is_file() and path.suffix in (".acl", ".asm", ".part"):
                key = path.relative_to(opts.root).as_posix()
                cases.append(dict(path=key, group="examples", pose=poses.get(key)))
        if not cases:
            parser.error("no ACL examples found")
    else:
        cases = json.loads(MANIFEST.read_text())
        inputs(opts.root, cases, opts.fetch)
    opts.refs = {}
    if opts.references:
        opts.refs = json.loads(MANIFEST.with_name("reference.json").read_text())
        inputs(opts.references, opts.refs.values(), opts.fetch)
    results = []
    for entry in cases:
        if opts.group and entry["group"] != opts.group:
            continue
        try:
            outcome = verify(opts, entry)
            if entry.get("pose"):
                outcome["alternate"] = verify(opts, entry, entry["pose"])
        except (subprocess.TimeoutExpired, ValueError, RuntimeError) as e:
            outcome = {"export": False, "error": {"message": str(e)}}
        results.append({**entry, **outcome})
        print(entry["path"], "exported" if outcome["export"] else outcome["error"]["message"],
              "measurement mismatch" if outcome.get("matched") is False else "",
              "component mismatch" if outcome.get("components", {}).get("agrees") is False else "",
              "reference mismatch" if outcome.get("agrees") is False else "", flush=True)
    if opts.report:
        opts.report.write_text(json.dumps(results, indent=2) + "\n")
    for group in sorted({r["group"] for r in results}):
        subset = [r for r in results if r["group"] == group]
        print(group, "files", len(subset), "exports", sum(r["export"] for r in subset),
              "verified", sum(bool(r.get("matched")) for r in subset))
    if opts.refs:
        print("Reference matches", sum(bool(r.get("agrees")) for r in results),
              "of", sum(r["path"] in opts.refs for r in results))
    if any(not r["export"] or r.get("matched") is False or r.get("agrees") is False
           or r.get("components", {}).get("agrees") is False
           or ("alternate" in r and (not r["alternate"]["export"]
                                    or r["alternate"].get("matched") is False)) for r in results):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
