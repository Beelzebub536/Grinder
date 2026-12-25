// Grinder viewer: draws the clip the server sends and turns drags into edit messages.
// All posing math happens in Rust; this page only renders and sends targets.
import * as THREE from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { TransformControls } from 'three/addons/controls/TransformControls.js';
import { MeshoptDecoder } from 'three/addons/libs/meshopt_decoder.module.js';

const TOKEN = new URLSearchParams(location.search).get('t');
const $ = (id) => document.getElementById(id);
// Std joint order from the server, and each joint's parent (for stick-figure ghosts)
const PARENT = [-1, 0, 1, 2, 3, 2, 5, 6, 7, 2, 9, 10, 11, 0, 13, 14, 15, 0, 17, 18, 19];
const HANDLES = { hips: 0, chest: 2, head: 4, lhand: 8, rhand: 12, lfoot: 15, rfoot: 19 };
const COLOR = (eff) => eff.startsWith('l') ? 0x3b82f6 : eff.startsWith('r') ? 0xef4444 : eff === 'weapon_tip' ? 0xeab308 : 0xd1d5db;

let S = null;            // last state from the server
let f = 0, playing = false, acc = 0;
let preview = null;      // {f, rot, hips, joints, tip} while dragging
let drag = null;         // {eff, plane, target}
let selected = null;     // effector picked for nudging / rotating
let ws = null, model = null, modelPath = null, pendingDrag = false;
let gizmoHold = null;    // rotation the user just set with the gizmo, kept until the server confirms it
let version = 0, ghostKey = '';
const nodes = new Map();
const flags = { balance: true, travel: false, onion: true, trails: false, advanced: false };
const basket = new Map(); // frame -> preview text; the server writes the final diff at send time

// ---------- scene ----------
const renderer = new THREE.WebGLRenderer({ antialias: true });
renderer.setPixelRatio(devicePixelRatio);
document.body.prepend(renderer.domElement);
const scene = new THREE.Scene();
scene.background = new THREE.Color(0x0f1117);
scene.add(new THREE.HemisphereLight(0xffffff, 0x334155, 2.2));
const sun = new THREE.DirectionalLight(0xffffff, 1.6);
sun.position.set(3, 6, 4);
scene.add(sun);
const camera = new THREE.PerspectiveCamera(40, 1, 0.01, 100);
const orbit = new OrbitControls(camera, renderer.domElement);
orbit.enableDamping = true;
const gizmo = new TransformControls(camera, renderer.domElement);
gizmo.setMode('rotate');
gizmo.setSpace('local');
scene.add(gizmo.getHelper());
gizmo.addEventListener('dragging-changed', (e) => {
  orbit.enabled = !e.value;
  if (!e.value && gizmo.object && selected) {
    gizmoHold = { node: gizmo.object, q: gizmo.object.quaternion.clone() };
    send({ t: 'rotate', clip: S.clip, f, std: S.stds[HANDLES[selected] ?? 0], q: gizmo.object.quaternion.toArray() });
  }
});
function clearGroup(g) {
  g.traverse((o) => { o.geometry?.dispose(); o.material?.dispose(); });
  g.clear();
}

const handleGroup = new THREE.Group(), ghostGroup = new THREE.Group(), trailGroup = new THREE.Group();
scene.add(handleGroup, ghostGroup, trailGroup);
const comDot = new THREE.Mesh(new THREE.CircleGeometry(1, 24), new THREE.MeshBasicMaterial({ color: 0x10b981, depthTest: false }));
comDot.rotation.x = -Math.PI / 2;
comDot.renderOrder = 5;
scene.add(comDot);
let grid = null;

function resize() {
  renderer.setSize(innerWidth, innerHeight);
  camera.aspect = innerWidth / innerHeight;
  camera.updateProjectionMatrix();
}
addEventListener('resize', resize);
resize();

// ---------- server link ----------
function connect() {
  ws = new WebSocket(`ws://${location.host}/ws?t=${TOKEN}`);
  ws.onopen = () => status('connected');
  ws.onclose = () => { status('disconnected — retrying…'); setTimeout(connect, 2000); };
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data);
    if (m.t === 'state') onState(m);
    else if (m.t === 'preview') { if (drag || pendingDrop) preview = m; }
    else if (m.t === 'added') { basket.set(m.f, m.text); renderBasket(); }
    else if (m.t === 'sent') { basket.clear(); $('note').value = ''; renderBasket(); toast('Sent. Now tell your AI: check feedback', true); }
    else if (m.t === 'error') { preview = null; pendingDrop = false; gizmoHold = null; renderTrack(); toast(m.msg, false, true); }
  };
}
let pendingDrop = false;
const send = (m) => ws && ws.readyState === 1 && ws.send(JSON.stringify(m));
const status = (s) => { $('status').textContent = s; };

function onState(m) {
  if (S && m.clip !== S.clip) { basket.clear(); renderBasket(); } // basket frames belong to one clip
  S = m;
  version++;
  preview = null; pendingDrop = false; gizmoHold = null;
  if (!S.len && S.len !== 0) { status('no clip yet — ask your AI to make one'); }
  f = Math.min(f, S.len ?? 0);
  if (S.model && S.model !== modelPath) loadModel();
  const sel = $('clip');
  sel.innerHTML = '';
  for (const c of S.clips) sel.add(new Option(c, c, false, c === S.clip));
  $('undo').disabled = !S.undo; $('redo').disabled = !S.redo;
  for (const b of document.querySelectorAll('[data-pin]')) b.setAttribute('aria-pressed', String((S.pins || []).includes(b.dataset.pin)));
  renderTrack(); buildHandles(); buildTrails();
  if (S.clip) status(`${S.clip} · ${S.len + 1} frames @ ${S.fps} fps${S.inbox ? ` · ${S.inbox} note(s) waiting for your AI` : ''}`);
}

function loadModel() {
  modelPath = S.model;
  if (model) { scene.remove(model); model.traverse((o) => { o.geometry?.dispose(); }); model = null; }
  if (grid) { scene.remove(grid); grid = null; }
  nodes.clear();
  gizmo.detach();
  const loader = new GLTFLoader();
  loader.setMeshoptDecoder(MeshoptDecoder);
  loader.load(`/model?t=${TOKEN}`, (g) => {
    model = g.scene;
    model.traverse((o) => { if (o.isMesh) o.frustumCulled = false; });
    for (const [obj, a] of g.parser.associations) if (a && a.nodes !== undefined && obj.isObject3D) nodes.set(a.nodes, obj);
    scene.add(model);
    const h = S.height || 1.8, o = new THREE.Vector3(...S.frame.origin);
    grid = new THREE.GridHelper(h * 4, 16, 0x3a4152, 0x252a36);
    grid.position.copy(o);
    scene.add(grid);
    comDot.scale.setScalar(h * 0.02);
    setView('side');
    buildTrails();
  }, undefined, (e) => toast(`Can't load the model: ${e.message || e}`, false, true));
}

// ---------- pose ----------
const V = (a) => new THREE.Vector3(a[0], a[1], a[2]);
function hipsShift(fr = f) {
  // world offset between the authored (travelling) hips and the in-place hips shown when Travel is off
  if (flags.travel || !S?.hips) return new THREE.Vector3();
  const hn = nodes.get(S.hipsNode);
  if (!hn?.parent) return new THREE.Vector3();
  hn.parent.updateWorldMatrix(true, false);
  return hn.parent.localToWorld(V(S.hips[fr])).sub(hn.parent.localToWorld(V(S.hipsInPlace[fr])));
}
function applyPose() {
  if (!S?.rot || !model) return;
  const p = preview && preview.f === f ? preview : null;
  const rot = p ? p.rot : S.rot[f];
  S.nodes.forEach((n, i) => {
    const o = nodes.get(n);
    if (!o || !rot[i] || (gizmo.dragging && o === gizmo.object)) return;
    if (gizmoHold?.node === o) o.quaternion.copy(gizmoHold.q); else o.quaternion.fromArray(rot[i]);
  });
  const hn = nodes.get(S.hipsNode);
  if (hn) {
    const h = p ? V(p.hips) : V(S.hips[f]);
    if (!flags.travel) h.add(V(S.hipsInPlace[f])).sub(V(S.hips[f]));
    hn.position.copy(h);
  }
  model.updateMatrixWorld(true);
}
function jointsAt(fr) {
  const p = preview && preview.f === fr ? preview : null;
  return p ? p.joints : S.joints[fr];
}
function handlePos(eff, shift) {
  if (eff === 'weapon_tip') {
    const t = preview && preview.f === f ? preview.tip : S.tip?.[f];
    return t ? V(t).sub(shift) : null;
  }
  const j = jointsAt(f)?.[HANDLES[eff]];
  return j ? V(j).sub(shift) : null;
}

function buildHandles() {
  clearGroup(handleGroup);
  if (!S?.joints) return;
  const r = (S.height || 1.8) * 0.022;
  const effs = [...Object.keys(HANDLES), ...(S.weapon ? ['weapon_tip'] : [])];
  for (const eff of effs) {
    if (eff !== 'weapon_tip' && !S.joints[0]?.[HANDLES[eff]]) continue;
    const m = new THREE.Mesh(new THREE.SphereGeometry(r, 16, 12), new THREE.MeshBasicMaterial({ color: COLOR(eff), depthTest: false, transparent: true, opacity: 0.9 }));
    m.renderOrder = 10;
    m.userData.eff = eff;
    handleGroup.add(m);
  }
}
function updateOverlays() {
  if (!S?.joints) return;
  const shift = hipsShift();
  for (const m of handleGroup.children) {
    const p = handlePos(m.userData.eff, shift);
    m.visible = !!p;
    if (p) m.position.copy(p);
    m.scale.setScalar(m.userData.eff === selected ? 1.5 : 1);
  }
  const c = S.com[f], out = S.out[f];
  comDot.position.set(c[0], S.frame.origin[1] + 0.002, c[2]).sub(new THREE.Vector3(shift.x, 0, shift.z));
  comDot.material.color.set(out > 0.03 ? 0xef4444 : 0x10b981);
  // ghosts only change with the frame, the state or the Travel toggle
  const key = `${version}|${f}|${flags.onion}|${flags.travel}`;
  if (key !== ghostKey) {
    ghostKey = key;
    clearGroup(ghostGroup);
    if (flags.onion && S.keys) {
      const prev = [...S.keys].reverse().find((k) => k < f), next = S.keys.find((k) => k > f);
      for (const k of [prev, next]) if (k !== undefined) ghostGroup.add(stick(S.joints[k], hipsShift(k), k < f ? 0x60a5fa : 0xf87171));
    }
  }
}
function stick(js, shift, color) {
  const pts = [];
  PARENT.forEach((p, i) => { if (p >= 0 && js[i] && js[p]) pts.push(V(js[p]).sub(shift), V(js[i]).sub(shift)); });
  return new THREE.LineSegments(new THREE.BufferGeometry().setFromPoints(pts), new THREE.LineBasicMaterial({ color, transparent: true, opacity: 0.45 }));
}
function buildTrails() {
  clearGroup(trailGroup);
  if (!flags.trails || !S?.joints || !model) return;
  const shifts = S.joints.map((_, k) => hipsShift(k));
  const line = (pts, color) => { if (pts.length > 1) trailGroup.add(new THREE.Line(new THREE.BufferGeometry().setFromPoints(pts), new THREE.LineBasicMaterial({ color }))); };
  for (const [i, color] of [[8, 0x3b82f6], [12, 0xef4444], [15, 0x93c5fd], [19, 0xfca5a5]]) {
    line(S.joints.flatMap((j, k) => (j[i] ? [V(j[i]).sub(shifts[k])] : [])), color);
  }
  if (S.tip) line(S.tip.map((t, k) => V(t).sub(shifts[k])), 0xeab308);
}

// ---------- camera ----------
function setView(v) {
  if (!S?.frame) return;
  const fr = S.frame, h = S.height || 1.8;
  const target = V(fr.origin).addScaledVector(V(fr.up), h * 0.55);
  const dir = { side: V(fr.right), front: V(fr.fwd), top: V(fr.up).addScaledVector(V(fr.fwd), 0.01) }[v];
  orbit.target.copy(target);
  camera.position.copy(target).addScaledVector(dir.normalize(), h * 2.6);
}
document.querySelectorAll('[data-view]').forEach((b) => b.onclick = () => setView(b.dataset.view));

// ---------- dragging ----------
const ray = new THREE.Raycaster(), ndc = new THREE.Vector2();
function pick(e) {
  ndc.set((e.clientX / innerWidth) * 2 - 1, -(e.clientY / innerHeight) * 2 + 1);
  ray.setFromCamera(ndc, camera);
  return ray.intersectObjects(handleGroup.children.filter((m) => m.visible))[0];
}
renderer.domElement.addEventListener('pointerdown', (e) => {
  if (gizmo.dragging || e.button !== 0) return;
  const hit = pick(e);
  if (!hit) return;
  const eff = hit.object.userData.eff;
  selectEff(eff);
  if (flags.advanced) return; // rotate mode: the gizmo does the work
  const normal = camera.getWorldDirection(new THREE.Vector3());
  drag = { eff, plane: new THREE.Plane().setFromNormalAndCoplanarPoint(normal, hit.object.position), target: null, moved: false };
  orbit.enabled = false;
  playing = false; $('play').textContent = 'Play';
  renderer.domElement.setPointerCapture(e.pointerId);
});
renderer.domElement.addEventListener('pointermove', (e) => {
  if (!drag) {
    renderer.domElement.style.cursor = pick(e) ? 'grab' : '';
    return;
  }
  ndc.set((e.clientX / innerWidth) * 2 - 1, -(e.clientY / innerHeight) * 2 + 1);
  ray.setFromCamera(ndc, camera);
  const p = ray.ray.intersectPlane(drag.plane, new THREE.Vector3());
  if (!p) return;
  drag.target = p.add(hipsShift()); // server works in the travelling space
  drag.moved = true;
  if (!pendingDrag) {
    pendingDrag = true;
    requestAnimationFrame(() => { pendingDrag = false; if (drag?.target) send({ t: 'drag', clip: S.clip, f, eff: drag.eff, p: drag.target.toArray(), bal: flags.balance }); });
  }
});
renderer.domElement.addEventListener('pointerup', () => {
  if (!drag) return;
  if (drag.moved && drag.target) { send({ t: 'drop', clip: S.clip, f, eff: drag.eff, p: drag.target.toArray(), bal: flags.balance }); pendingDrop = true; }
  drag = null;
  orbit.enabled = true;
});
function selectEff(eff) {
  selected = eff;
  $('nudge').style.display = eff ? 'block' : 'none';
  $('nudge-name').textContent = eff || '';
  gizmo.detach();
  if (eff && flags.advanced && eff !== 'weapon_tip') {
    const o = nodes.get(S.nodes[HANDLES[eff]]);
    if (o) gizmo.attach(o);
  }
}
document.querySelectorAll('[data-n]').forEach((b) => b.onclick = (e) => {
  if (!selected || !S) return;
  const [a, u, r] = b.dataset.n.split(',').map(Number), step = e.shiftKey ? 0.05 : 0.01;
  const p = handlePos(selected, new THREE.Vector3());
  if (!p) return;
  const fr = S.frame;
  p.addScaledVector(V(fr.fwd), a * step).addScaledVector(V(fr.up), u * step).addScaledVector(V(fr.right), r * step);
  send({ t: 'drop', clip: S.clip, f, eff: selected, p: p.toArray(), bal: flags.balance });
});

// ---------- timeline ----------
function renderTrack() {
  const t = $('track');
  t.innerHTML = '';
  if (!S?.len) return;
  const x = (fr) => `${(fr / S.len) * 100}%`;
  for (let i = 0; i <= S.len; i++) { const d = document.createElement('div'); d.className = 'tick'; d.style.left = x(i); t.append(d); }
  for (const [name, fr] of S.events || []) { const d = document.createElement('div'); d.className = 'event'; d.style.left = x(fr); d.textContent = name; t.append(d); }
  for (const k of S.keys) {
    const d = document.createElement('div');
    d.className = 'key' + (S.edited.includes(k) ? ' edited' : '');
    d.style.left = x(k);
    d.title = `key f${k} — drag to move it`;
    d.onpointerdown = (e) => { e.stopPropagation(); d.setPointerCapture(e.pointerId); d.dataset.from = k; };
    d.onpointermove = (e) => { if (d.dataset.from) d.style.left = x(frameAt(e)); };
    d.onpointerup = (e) => { const from = +d.dataset.from, to = frameAt(e); delete d.dataset.from; if (to !== from) send({ t: 'retime', clip: S.clip, from, to }); else setFrame(to); };
    t.append(d);
  }
  const h = document.createElement('div'); h.className = 'head'; h.id = 'head'; t.append(h);
  updateHead();
}
function frameAt(e) {
  const r = $('track').getBoundingClientRect();
  return Math.round(Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * S.len);
}
function updateHead() {
  const h = $('head');
  if (h && S?.len) h.style.left = `${(f / S.len) * 100}%`;
  $('frame').textContent = S?.len !== undefined ? `f ${f} / ${S.len}` : '–';
  $('track').setAttribute('aria-valuenow', f);
}
function setFrame(fr) { if (!S?.len && S?.len !== 0) return; f = Math.max(0, Math.min(S.len, fr)); updateHead(); }
let scrubbing = false;
$('track').onpointerdown = (e) => { scrubbing = true; $('track').setPointerCapture(e.pointerId); setFrame(frameAt(e)); };
$('track').onpointermove = (e) => { if (scrubbing) setFrame(frameAt(e)); };
$('track').onpointerup = () => { scrubbing = false; };

// ---------- controls ----------
const togglePlay = () => { playing = !playing; $('play').textContent = playing ? 'Pause' : 'Play'; };
$('play').onclick = togglePlay;
$('prev').onclick = () => setFrame(f - 1);
$('next').onclick = () => setFrame(f + 1);
$('undo').onclick = () => send({ t: 'undo' });
$('redo').onclick = () => send({ t: 'redo' });
$('clip').onchange = (e) => send({ t: 'clip', name: e.target.value });
document.querySelectorAll('[data-pin]').forEach((b) => b.onclick = () => send({ t: 'pin', clip: S.clip, eff: b.dataset.pin }));
for (const k of Object.keys(flags)) {
  $(k).onclick = () => {
    flags[k] = !flags[k];
    $(k).setAttribute('aria-pressed', String(flags[k]));
    if (k === 'trails' || k === 'travel') buildTrails();
    if (k === 'advanced') selectEff(selected);
  };
}
$('add').onclick = () => send({ t: 'add', clip: S.clip, f });
$('send').onclick = () => send({ t: 'send', clip: S.clip, frames: [...basket.keys()], note: $('note').value });
$('note').oninput = () => renderBasket();
$('copy').onclick = () => navigator.clipboard?.writeText('check feedback');
function renderBasket() {
  const ul = $('basket');
  ul.innerHTML = '';
  for (const [fr, text] of basket) {
    const li = document.createElement('li');
    const s = document.createElement('span'); s.textContent = text;
    const x = document.createElement('button'); x.textContent = '✕'; x.setAttribute('aria-label', `Remove frame ${fr}`);
    x.onclick = () => { basket.delete(fr); renderBasket(); };
    li.append(s, x); ul.append(li);
  }
  $('send').disabled = !basket.size && !$('note').value.trim();
}
let toastTimer = 0;
function toast(text, withCopy = false, bad = false) {
  const t = $('toast');
  $('toast-text').textContent = text;
  $('copy').style.display = withCopy ? '' : 'none';
  t.className = bad ? 'bad' : '';
  t.style.display = 'flex';
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { t.style.display = 'none'; }, withCopy ? 12000 : 5000);
}
addEventListener('keydown', (e) => {
  if (e.target.tagName === 'TEXTAREA' || e.target.tagName === 'SELECT') return;
  if (e.key === ' ' && e.target.tagName === 'BUTTON') return; // let Space press the button
  if (e.key === ' ') { e.preventDefault(); togglePlay(); }
  else if (e.key === 'ArrowLeft') setFrame(f - 1);
  else if (e.key === 'ArrowRight') setFrame(f + 1);
  else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'z') { e.preventDefault(); send({ t: e.shiftKey ? 'redo' : 'undo' }); }
  else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'y') { e.preventDefault(); send({ t: 'redo' }); }
  else if (e.key === 'Escape') selectEff(null);
});

// ---------- loop ----------
const clock = new THREE.Clock();
renderer.setAnimationLoop(() => {
  const dt = clock.getDelta();
  if (playing && S?.len) {
    acc += dt * S.fps * Number($('speed').value);
    while (acc >= 1) { acc -= 1; f = f >= S.len ? 0 : f + 1; }
    updateHead();
  }
  applyPose();
  updateOverlays();
  orbit.update();
  renderer.render(scene, camera);
});
connect();
