import init, { Assembly } from "./ardor_cad.js";

// One worker owns one assembly. Never fetch a file named by a model.
let session;

function run({ op, entry, files, values, pose }) {
  if (op === "open") {
    if (session) throw new Error("Close the current assembly first");
    if (typeof entry !== "string" || !files) throw new Error("Expected entry and files");
    const next = new Assembly(entry, JSON.stringify(files));
    try {
      const scene = JSON.parse(next.scene().join(""));
      session = next;
      return scene;
    } catch (error) {
      if (!(error instanceof WebAssembly.RuntimeError)) next.free();
      throw error;
    }
  }
  if (op === "close") {
    session?.free();
    session = undefined;
    return null;
  }
  if (!session) throw new Error("Open an assembly first");
  switch (op) {
    case "scene": return JSON.parse(session.scene().join(""));
    case "state": return JSON.parse(session.state());
    case "move":
      if (!values) throw new Error("Expected joint values");
      return JSON.parse(session.set_joints(JSON.stringify(values)));
    case "pose":
      if (pose != null && typeof pose !== "string") throw new Error("Expected a pose name or null");
      return JSON.parse(session.set_pose(pose));
    default: throw new Error("Unknown assembly command");
  }
}

self.onmessage = async ({ data }) => {
  const id = data?.id;
  try {
    const { memory } = await init();
    const result = run(data);
    self.postMessage({ id, result, memoryBytes: memory.buffer.byteLength });
  } catch (error) {
    // Rust diagnostics retain file, line, column, choices and import chain.
    let detail = { code: "worker_error", message: String(error) };
    if (typeof error === "string") {
      try { detail = JSON.parse(error); } catch { /* Non-ACL error. */ }
    }
    self.postMessage({ id, error: detail });
  }
};
