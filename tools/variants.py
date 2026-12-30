"""Check trimmed rounds and curved skins against pinned Partdown 3 files."""
import argparse
import hashlib
import json
import math
from pathlib import Path

from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.IFSelect import IFSelect_RetDone
from OCP.IntCurvesFace import IntCurvesFace_ShapeIntersector
from OCP.gp import gp_Dir, gp_Lin, gp_Pnt
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_SOLID

import projects
import verify

BASE = ("https://github.com/az9713/claude-3d-build-poinsettias-stand/"
        "blob/0b8697801060ab3a18c6990d4eea458bb8b873db/")
FILES = {
    "project/bract.part.txt": "268389262442802720e6f24c72317101dbbf3386e3e39035e95ee473e5bc940f",
    "project/leaf.part.txt": "41096171609d42bb3215afc78aff36b86b5b1b24b154b7a7d379503543b53d3e",
    "exports/poinsettia-stand.step": "7f51e7b0b01f642126eb754917dd2b586e72cd69624f35c417180f1fb0044e5f",
}


def reference(reader, label):
    # Use the STEP entity label, independent of its order or installed pose.
    index = reader.StepModel().NextNumberForLabel(label)
    reader.ClearShapes()
    if not index or not reader.TransferOne(index):
        raise ValueError(f"missing STEP entity {label}")
    shape = reader.OneShape()
    if shape.ShapeType() != TopAbs_SOLID or not BRepCheck_Analyzer(shape).IsValid():
        raise ValueError(f"invalid STEP reference {label}")
    return dict(label=label, **verify.properties(shape))


def brow_section(path):
    """Check the top of the stock where the side profile crosses the cap."""
    reader = STEPControl_Reader()
    if reader.ReadFile(str(path)) != IFSelect_RetDone or not reader.TransferRoots():
        raise ValueError("cannot read front band")
    line = IntCurvesFace_ShapeIntersector()
    line.Load(reader.OneShape(), 1e-7)
    errors = []
    for i in range(15):
        radius = 84.1 + i * 0.2
        ray = gp_Lin(gp_Pnt(0, -15 - radius, 40), gp_Dir(0, 0, -1))
        line.Perform(ray, 0, 42)
        if not line.IsDone() or not line.NbPnt():
            raise ValueError(f"missing top at radius {radius} mm")
        height = max(line.Pnt(k + 1).Z() for k in range(line.NbPnt()))
        offset = max(0, 85.2 - radius, radius - 85.8)
        expected = 34 - 1.2 + math.sqrt(1.2**2 - offset**2)
        errors.append(abs(height - expected))
    return {"section_samples": len(errors), "max_height_error_mm": max(errors)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--acl", type=Path, default=Path("target/release/acl"))
    parser.add_argument("--fetch", action="store_true")
    parser.add_argument("--report", type=Path, required=True)
    opts = parser.parse_args()
    opts.refs = {}
    opts.occt = True
    tail, band, front = "3/ekor.part", "4/rear_band.part", "4/front_band.part"
    records = [r for r in projects.entries([3, 4]) if r["path"] in (tail, band, front)]
    records.extend(dict(path=Path(path).name, url=BASE + path, sha256=digest)
                   for path, digest in FILES.items())
    verify.inputs(opts.root, records, opts.fetch)
    by_name = {r["path"]: r for r in records}
    reader = STEPControl_Reader()
    if reader.ReadFile(str(opts.root / "poinsettia-stand.step")) != IFSelect_RetDone:
        raise ValueError("cannot read publisher STEP")
    cases = [(tail, {"wide": 8}, None), (tail, {"wide": 14}, None), (band, {"inner_r": 94}, None)]
    cases.extend([(front, {}, None), (front, {"inner_r": 90}, None)])
    for name, label, inches in [
        ("bract", "#19923", ()), ("bract", "#20882", (2.3, 1.2, 0.3)),
        ("leaf", "#22949", ()), ("bract", "#23990", (3, 1.8, 0.4)),
    ]:
        settings = {k: v * 25.4 for k, v in zip(("long", "wide", "droop"), inches)}
        cases.append((name + ".part.txt", settings, reference(reader, label)))

    rows = []
    for name, settings, target in cases:
        opts.integration = "kronrod" if target else "gauss"
        row = dict(path=name, overrides_mm=settings, reference=target, ok=True)
        for fmt in ("step", "stl"):
            opts.format = fmt
            inspect = brow_section if name == front and not settings else None
            result = verify.verify(opts, by_name[name], overrides=settings, inspect_step=inspect)
            row[fmt] = result
            row["ok"] &= result["export"] and result["matched"] and result["solids"] == 1
            if fmt == "step" and inspect and row["ok"]:
                row["ok"] &= result["max_height_error_mm"] < 1e-5
        if target and row["ok"]:
            got = row["step"]["occt"]
            row["center_error_mm"] = math.dist(got["center_mm"], target["center_mm"])
            row["ok"] &= verify.same(got, target) and row["center_error_mm"] < 0.001
        rows.append(row)
        print(name, settings, row["ok"], flush=True)
    report = dict(acl_sha256=hashlib.sha256(opts.acl.read_bytes()).hexdigest(), inputs=records, cases=rows)
    opts.report.write_text(json.dumps(report, indent=2) + "\n")
    if not all(row["ok"] for row in rows):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
