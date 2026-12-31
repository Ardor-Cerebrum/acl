import { connect } from "./client.js";

function equal(actual, expected, path) {
  if (actual === expected) return;
  if (typeof actual === "number" && typeof expected === "number" && Math.abs(actual - expected) < 1e-7) return;
  if (expected && actual && typeof expected === "object" && typeof actual === "object"
      && Array.isArray(actual) === Array.isArray(expected)
      && Object.keys(actual).length === Object.keys(expected).length) {
    for (const [key, value] of Object.entries(expected)) equal(actual[key], value, path + "." + key);
    return;
  }
  throw new Error(path + ": " + JSON.stringify(actual)?.slice(0, 180));
}

async function verify() {
  const { send, terminate } = connect();
  const project = await (await fetch("slider.json")).json();
  const native = await (await fetch("native.json")).json();
  const check = ({ assets, ...frame }, expected) => {
    equal(frame, expected, "scene");
    equal(Object.keys(assets.instances).sort(), Object.keys(frame.transforms).sort(), "instances");
    for (const { geometry } of Object.values(assets.instances)) {
      if (!assets.geometries[geometry].faces.some(face => face.triangles.length)) throw new Error("empty mesh");
    }
  };
  await send("open", { entry: project.entry, files: { [project.entry]: project.files[project.entry] } }).then(
    () => { throw new Error("missing sibling accepted"); },
    error => equal([error.code, error.file, error.line], ["import_failed", project.entry, 4], "missing file"),
  );
  const opened = await send("open", project);
  check(opened.result, native.rest);
  const { result } = await send("move", { values: { lift: 4.5 } });
  equal(result.transforms, { slider: native.moved.transforms.slider }, "delta");
  if (result.assets) throw new Error("unexpected mesh replacement");
  check((await send("scene")).result, native.moved);
  await send("move", { values: { lift: 31 } }).then(
    () => { throw new Error("invalid lift accepted"); },
    error => equal(error, native.invalid, "diagnostic"),
  );
  equal((await send("state")).result, native.state, "last accepted state");
  check((await send("scene")).result, native.moved);
  await send("pose", { pose: "raised" });
  check((await send("scene")).result, native.raised);
  await send("pose", { pose: null });
  check((await send("scene")).result, native.rest);
  await send("close");
  await send("scene").then(
    () => { throw new Error("closed session reused"); },
    error => equal(error.code, "worker_error", "closed"),
  );
  const board = await send("open", native.xiao);
  check(board.result, native.board);
  await send("close");
  const sizes = [];
  for (let i = 0; i < 20; i++) {
    await send("open", project);
    await send("move", { values: { lift: 4.5 } });
    check((await send("scene")).result, native.moved);
    sizes.push((await send("close")).memoryBytes);
  }
  terminate();
  return `pass/slider=${opened.memoryBytes}/xiao=${board.memoryBytes}/cycle1=${sizes[0]}/cycle20=${sizes.at(-1)}`;
}

verify().catch(error => "fail/" + encodeURIComponent(error.message ?? String(error)))
  .then(result => fetch("/result/" + result));
