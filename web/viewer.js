import { connect } from "./client.js";

// Keep the two local meshes on the GPU. A pose only replaces world matrices.
function renderer(canvas, assets, transforms) {
  const gl = canvas.getContext("webgl2", { antialias: true });
  if (!gl) throw new Error("This viewer needs WebGL 2");
  const program = gl.createProgram();
  function shader(type, source) {
    const part = gl.createShader(type);
    gl.shaderSource(part, "#version 300 es\n" + source);
    gl.compileShader(part);
    if (!gl.getShaderParameter(part, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(part));
    gl.attachShader(program, part);
  }
  shader(gl.VERTEX_SHADER, `
    layout(location=0) in vec3 p;
    layout(location=1) in vec3 n;
    uniform mat4 world;
    uniform mat3 view;
    uniform vec2 scale;
    out vec3 normal;
    void main() {
      vec3 v = view * ((world * vec4(p, 1.)).xyz - vec3(0., 0., 17.));
      gl_Position = vec4(v.xy * scale, -v.z / 100., 1.);
      normal = view * mat3(world) * n;
    }`);
  shader(gl.FRAGMENT_SHADER, `
    precision highp float;
    in vec3 normal;
    uniform vec3 color;
    out vec4 pixel;
    void main() {
      vec3 n = normalize(normal);
      vec3 light = normalize(vec3(-.4, .8, .6));
      float specular = pow(max(0., dot(n, normalize(light + vec3(0., 0., 1.)))), 24.);
      pixel = vec4(color * (.62 + .5 * dot(n, light)) + .15 * specular, 1.);
    }`);
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
  gl.useProgram(program);
  gl.enable(gl.DEPTH_TEST);
  const uniform = key => gl.getUniformLocation(program, key);
  const meshes = new Map();
  for (const [id, mesh] of Object.entries(assets.geometries)) {
    const vertices = [];
    for (const face of mesh.faces) {
      for (const tri of face.triangles) {
        for (const i of tri) vertices.push(...face.positions_mm[i], ...face.normals[i]);
      }
    }
    const array = gl.createVertexArray();
    gl.bindVertexArray(array);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(vertices), gl.STATIC_DRAW);
    for (const i of [0, 1]) {
      gl.enableVertexAttribArray(i);
      gl.vertexAttribPointer(i, 3, gl.FLOAT, false, 24, i * 12);
    }
    const color = mesh.color.slice(1).match(/../g).map(hex => parseInt(hex, 16) / 255);
    meshes.set(id, { array, color, count: vertices.length / 6 });
  }
  let yaw = 0.48, pitch = 0.67;
  function draw() {
    const { width, height } = canvas;
    const extent = Math.min(width / 40, height / 41);
    gl.viewport(0, 0, width, height);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.uniform2f(uniform("scale"), extent / width, extent / height);
    const c = Math.cos(yaw), s = Math.sin(yaw), a = Math.cos(pitch), b = Math.sin(pitch);
    gl.uniformMatrix3fv(uniform("view"), false, [c,-s*b,s*a, s,c*b,-c*a, 0,a,b]);
    for (const [path, instance] of Object.entries(assets.instances)) {
      const mesh = meshes.get(instance.geometry);
      gl.bindVertexArray(mesh.array);
      gl.uniform3fv(uniform("color"), mesh.color);
      const rows = transforms[path];
      gl.uniformMatrix4fv(uniform("world"), false, rows.flatMap((_, i) => rows.map(row => row[i])));
      gl.drawArrays(gl.TRIANGLES, 0, mesh.count);
    }
  }
  new ResizeObserver(() => {
    canvas.width = Math.round(canvas.clientWidth * devicePixelRatio);
    canvas.height = Math.round(canvas.clientHeight * devicePixelRatio);
    draw();
  }).observe(canvas);
  canvas.onpointerdown = e => canvas.setPointerCapture(e.pointerId);
  canvas.onpointermove = e => {
    if (!canvas.hasPointerCapture(e.pointerId)) return;
    yaw += e.movementX * 0.01;
    pitch = Math.max(-1.55, Math.min(1.55, pitch + e.movementY * 0.01));
    draw();
  };
  return draw;
}

const { send, terminate } = connect();
const project = await (await fetch("slider.json")).json();
const { result: scene } = await send("open", project);
const draw = renderer(document.querySelector("canvas"), scene.assets, scene.transforms);
const slider = document.querySelector("#lift");
const status = document.querySelector("#status");
const rest = scene.transforms.slider[2][3];
function display(update) {
  Object.assign(scene.transforms, update.transforms);
  if (update.checks) scene.checks = update.checks;
  slider.value = scene.transforms.slider[2][3] - rest;
  document.querySelector("output").textContent = Number(slider.value).toFixed(1) + " mm";
  const size = update.size_mm.map(n => Number(n.toFixed(2))).join(" × ");
  status.textContent = `${update.solids} solids · ${size} mm`;
  const gap = scene.checks.find(check => check.kind === "clearance");
  document.querySelector("#clearance").textContent = "Clearance " + gap.measured.toFixed(2) + " mm · Minimum " + gap.limit + " mm";
  draw();
}
async function update(op, args) {
  try {
    display((await send(op, args)).result);
  } catch (error) {
    slider.value = scene.transforms.slider[2][3] - rest;
    status.textContent = error.message;
  }
}
display(scene);
for (const control of document.querySelectorAll("button, input")) control.disabled = false;
slider.oninput = () => update("move", { values: { lift: slider.valueAsNumber } });
document.querySelector("#reset").onclick = () => update("pose", { pose: null });
document.querySelector("#raise").onclick = () => update("pose", { pose: "raised" });
window.addEventListener("pagehide", event => {
  if (!event.persisted) terminate();
});
