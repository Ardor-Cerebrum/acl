export function connect() {
  const worker = new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
  const pending = new Map();
  let nextId = 0;
  let stopped;
  worker.onmessage = ({ data }) => {
    const request = pending.get(data.id);
    if (!request) return;
    pending.delete(data.id);
    if (data.error) request.reject(data.error);
    else request.resolve(data);
  };
  function terminate(reason = new Error("Assembly worker stopped")) {
    stopped = reason;
    worker.terminate();
    for (const request of pending.values()) request.reject(reason);
    pending.clear();
  }
  worker.onerror = event => terminate(new Error(event.message));
  const send = (op, args = {}) => new Promise((resolve, reject) => {
    if (stopped) return reject(stopped);
    const id = ++nextId;
    worker.postMessage({ ...args, op, id });
    pending.set(id, { resolve, reject });
  });
  return { send, terminate };
}
