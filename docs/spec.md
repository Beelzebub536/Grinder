# Grinder — design spec (v1)

*Working name. Status: draft for approval. Date: 2026-12-25. No code yet.*

## 1. What and why

An open-source MCP server that lets any AI agent make **3D character animations**
(attacks first) cheaply, and lets a beginner watch the result and fix small things
by hand.

Why: making attack moves from scratch is hard for beginners. Blender MCP works but is
heavy (Blender install, many screenshots → many tokens). This tool does only character
movement, runs on any laptop (no GPU, no Blender), and talks to the AI mostly in short
text and numbers.

Who: indie/beginner game devs, starting with the author's three.js PvP game.
Success: an AI makes a usable attack clip that drops into three.js, Godot and Blender;
a beginner fixes it in the viewer without reading a manual; the project earns adoption
(stars) because nothing else does this.

## 2. Goals, non-goals, anti-goals

**Goals**
1. **Accurate output**: feet stay planted, no limbs through the body, no joint popping,
   body balanced unless airborne. Verified by numbers, not by eye.
2. **Easy export**: one GLB that works in three.js, Godot 4 and Blender.
3. **Few tokens**: text-first tools, terse replies, failures only. Target: authoring +
   checking one attack clip costs < 10k tokens of tool input/output; all tool schemas
   together < 1.5k tokens.
4. **Any MCP client**: Claude Code, opencode, Codex CLI, Cursor, Gemini CLI, local
   models. Must work for models that cannot see images.
5. **Beginner editing**: Cascadeur-style dragging in a viewer, undo, and a way to send
   specific frame fixes back to the AI.

**Non-goals (v1)**: mesh modeling; 2D / 2.5D / pixel art; auto-rigging a mesh with no
skeleton; asset-store browser; full physics simulation (Cascadeur "AutoPhysics");
text-to-motion ML models; VFX (hit-stop, shake, particles — the game's job).

**Anti-goals** (failure even if it works): needs a GPU or Blender; needs screenshots to
be accurate; only works with Claude; a beginner has to rotate individual bones to fix
anything; exported file breaks in one of the three target engines.

## 3. Prior art and what we do differently

| Project | What it does | Gap we fill |
|---|---|---|
| blender-mcp | AI drives all of Blender | Heavy, screenshot loop, general-purpose |
| kimodo-mcp (NVIDIA Kimodo) | Diffusion model makes motion from text | Needs NVIDIA GPU + weights; mocap-style, hard to steer to stylized game attacks |
| mixamo-mcp (two projects) | Picks existing Mixamo clips via browser automation | Adobe account; can't create new moves |
| animatic-mcp, stickman-mcp, spine2d-animation-mcp | 2D animation | No 3D, no glTF |
| Mesh2Motion | Free three.js web app: rig + apply library animations | No AI, no MCP; but a source of CC0 rigs/clips |
| Cascadeur | Pro animation app, AI-assisted posing | Closed, not AI-agent driven |

**Ours**: the agent *authors* new motion from short goal commands; accuracy comes from an
IK solver + numeric checks; no GPU/Blender; beginner viewer with drag posing; any client.

## 4. Approaches considered

**Overall architecture**
- **A. Chosen — one Rust binary**: MCP over stdio + a tiny local web server that serves a
  three.js viewer page. All math (IK, checks, export) lives in Rust once; the viewer only
  draws and sends drags. Light, offline, single download.
- B. Native Rust viewer (egui + wgpu or Bevy): heavier build, GPU deps, slower to make a
  polished drag UI. Rejected.
- C. Wrap Blender: exactly the weight we avoid. Rejected.
- D. ML text-to-motion core: GPU, weights, licenses, hard to steer. Rejected (could be an
  optional plugin later).

**How the AI describes motion**
- **Chosen — goals + IK**: "right hand at fwd 0.7 up 1.45, left foot pinned, hips yaw −30".
  LLMs are much better at positions than joint-angle math. Direct angles stay available
  for spine/head/wrist where goals don't fit.
- Rejected: angles only (the starting idea's "r_thigh pitch 90") — inaccurate, many retries.

**Language**: Rust (fast, safe, good libraries). C rejected: same speed, more risk, no gain.

**License**: **MIT OR Apache-2.0** (Rust ecosystem norm, easy for others to adopt).
Bundled art must be CC0.

## 5. Architecture

```
AI client ──stdio/MCP──┐
                       ▼
                 grinder (Rust)
   core: skeleton · clip · IK · checks · glTF in/out · contact sheet
   state: project file on disk + in-memory undo log
                       ▲
browser viewer ──WebSocket (127.0.0.1)──┘   three.js page embedded in the binary
```

- One process per AI client. Viewer starts on demand (`viewer` tool), on a free
  localhost port. AI and viewer edit the same in-memory project through the same core
  functions; every change is broadcast to the viewer and saved to disk.
- Viewer assets (HTML/JS, three.js module, GLTFLoader, OrbitControls, TransformControls)
  are embedded with `include_bytes!` — no CDN, works offline.
- Code layout: one crate, modules `core/*`, `mcp`, `viewer`. Split into crates only when a
  second front-end appears (e.g. sprite renderer).

**Crates (checked)**
- `rmcp` — official Rust MCP SDK; `#[tool_router(server_handler)]` + `#[tool]` macros,
  stdio transport; `CallToolResult.content` holds text or image blocks.
- `gltf` 1.4.1 (MIT/Apache) — read skins, nodes, animations. Writing: serialize
  `gltf_json::Root` (builder to confirm exact write path).
- `tiny-skia` — CPU 2D drawing; `Pixmap::stroke_path`, `encode_png`.
- `axum` 0.8 with feature `ws` (`WebSocketUpgrade`, `on_upgrade`) + `tokio` (rmcp already uses it).
- `glam` — vector/quaternion math.
- IK: **write our own small solver** (analytic two-bone per limb with pole hint, spine
  distribution, hips shift for balance). `rebirth-ik` (MIT, full-body FABRIK) exists but is
  one version, 96 downloads, published Oct 2026 — too new to depend on; may revisit.

## 6. Data model

- **Standard skeleton** (semantic names): `hips, spine, chest, neck, head,
  l/r_shoulder, l/r_upperarm, l/r_forearm, l/r_hand, l/r_thigh, l/r_shin, l/r_foot, l/r_toe`,
  plus optional `weapon` (child of a hand, with a length → `weapon_tip` point).
- **Rig**: a loaded GLB + mapping `standard name → model bone`. Unmapped bones (fingers,
  hair) keep rest pose. Rest pose from the skin's bind pose.
- **Clip**: name, fps (default 30), length in frames, keyframes. A key stores solved local
  rotations for mapped bones + hips translation, plus the goal commands that produced it
  (so the AI can read intent back). Also: **pins** (effector + frame range), **ease** per
  segment, **events** (e.g. `hit` at frame 9), **airborne** ranges.
- **Source of truth** *(builder-check call)*: the solved rotations are the truth (they are
  what exports). Goals are kept as provenance only. Between keys, rotations are slerped with
  the segment's ease; pinned effectors are then re-solved per frame. A manual edit (drag or
  gizmo) re-solves the key and marks its stored goals `edited`, so stale goals are never
  shown as intent. Gizmo edits appear in feedback as `<bone> yaw/pitch/roll` lines.
- **Rotation frame** *(builder-check call)*: `yaw/pitch/roll` are measured in the
  character's frame (yaw about up, pitch about right, roll about fwd), applied at that bone,
  relative to its rest pose — never the rig's raw bone axes. Same command works on any rig.
- **Units** *(builder-check call)*: positions are meters. `rig info` prints character height
  so the AI scales targets. Saved poses are stored as rotations, so they carry across rigs.
- **Saved poses**: named poses (`idle`, `guard`, user-saved) reusable across clips.
- **Project file**: `<name>.grinder.json` next to the GLB; compact JSON, human-diffable.
- Coordinates: character-local, meters, glTF axes (+Y up, character faces +Z). The AI
  never sees raw axes: it uses `fwd/back`, `up/down`, `left/right` (character's own sides).

## 7. Animation command language (what the AI writes)

Line-based, one or many lines per `pose` call:

```
clip punch_r len 24 fps 30 from idle
f0 = idle
f6: rhand at fwd 0.15 up 1.35 right 0.1 ; hips yaw -25 ; chest yaw -20 ; rknee aim fwd
f9: rhand at fwd 0.75 up 1.45 right 0.05 ; hips yaw 20 ; chest yaw 25
lfoot pin f0-24 ; rfoot pin f0-24
f9-12 hold
f24 = idle
ease f6-9 in ; ease f12-24 out
event hit f9
```

- Effectors: `hips chest head lhand rhand lfoot rfoot weapon_tip`; pole hints
  `lknee rknee lelbow relbow aim <dir>`.
- Direction goals *(builder-check call)*: `rhand face <dir>` (palm/fist direction) and
  `weapon aim <dir>` (blade direction; solves the wrist). Needed for swings.
- The weapon is **virtual** *(builder-check call)*: a length attached to a hand, used for
  `weapon_tip`, arcs and checks. Export adds no node; the game attaches its weapon mesh to
  the hand bone, as three.js/Godot games normally do.
- `at` = absolute (relative to the character's ground origin); `move` = relative to current.
- `<bone> yaw|pitch|roll <deg>` = direct rotation (FK).
- `pin` re-solves IK on **every frame** in range, so planted feet never slide between keys.
- `fN = <pose|fM>`, `hold`, `ease in|out|inout|linear|step`, `event`, `airborne fA-B`,
  `del fN`, `save pose <name> fN`.
- Unknown words → one-line error naming the bad token and the closest valid one.
- The full cheat sheet lives in the `pose` tool description (≤ 400 tokens), including a
  3-line attack recipe: readable anticipation, fast strike (2–4 frames @30fps), short
  hold on impact, overshoot, recovery back to idle.

## 8. MCP tools (9)

All replies are plain text, terse, no JSON padding. Numbers rounded (cm, degrees).

| Tool | Input | Output (example) |
|---|---|---|
| `rig` | `load <path>` / `builtin` / `map <std>=<bone> ...` / `info` | `52 bones, mapped 20/20` or unmapped list: `? Bone_017 (0.21,1.32,0.02) parent Bone_016` |
| `clip` | `new/list/use/delete/rename/fps/len` | `punch_r 24f@30 keys:0,6,9,12,24` |
| `pose` | command lines (§7) | `ok 5 keys` + warnings only |
| `check` | clip, optional frame range, optional check names | `ok 7/9` then one line per failure |
| `inspect` | frames + effectors/joints | `f9 rhand 0,145,75 lfoot 10,0,0` (cm) |
| `contact_sheet` | frames or `every N`, view `side/front/top` | one PNG (see §9) |
| `export` | path, clips, `glb` | `wrote punch_r.glb 3 clips 412KB` |
| `viewer` | — | URL to open |
| `feedback` | — | user's sent frame fixes + notes (§10), then marks them read |

**Which rigs**: any **humanoid** skeleton, whatever its bone names, bone count or rest
pose (T or A). Non-humanoids (animals, creatures) are out of v1; see §15.

**Rig mapping without screenshots**: rule-based auto-map for broad conventions only —
Mixamo `mixamorig:*`, Unreal `pelvis/upperarm_l`, Rigify `DEF-*`, VRM humanoid, the
built-in standard — then a general fallback from skeleton shape (chains down to the feet,
branches off the chest, left/right by side).
**No rules for any single character pack.** The author's Quaternius Universal Base
Characters rig is a *blind* test: it goes through the general path like an unknown user's
rig, and any failure is fixed in the general path, never with a special case. Leftovers are listed as text with position + parent so the agent can
map them with `rig map`. Contact sheet of the rest pose is the fallback only when names are
meaningless. User confirms/fixes the mapping in the viewer.

**Built-in model**: one CC0 humanoid (candidate: Mesh2Motion's human rig). Not a
Quaternius character, so the author's blind test stays blind. Builder must confirm the
license file before bundling.

## 9. Numeric checks (replace screenshots)

Each check reports only problems, with frame range and size. Defaults tunable per call.

| Check | Fails when |
|---|---|
| `slide` | a pinned or grounded foot moves > 1 cm |
| `ground` | a foot/hand goes > 1 cm below floor; both feet > 5 cm up outside `airborne` |
| `balance` | center of mass (standard segment-mass table) projects > 3 cm outside the feet's support polygon for > 3 frames, outside `airborne` |
| `limits` | joint outside humanoid range table (e.g. elbow/knee bending backwards) |
| `clip` | capsules of non-adjacent body segments intersect (self-clipping) |
| `pop` | angular velocity spike or quaternion flip between frames |
| `arc` | hand / weapon-tip path changes direction sharply mid-strike (jerky arc) |
| `timing` | always prints one summary line: anticipation / strike / hold / recovery frames, peak strike speed and its frame; warns on obviously weak timing (strike slower than anticipation) |
| `ends` | first/last frame differs from `idle` by > threshold (bad blending in game) |

**Contact sheet**: tiny-skia stick figure, N frames tiled into ONE PNG (~128 px cells,
max ~768 px wide ≈ a few hundred image tokens). Left limbs blue, right red, floor line,
COM dot, weapon line, frame number per cell. Optional: models that can't see images just
skip it.

## 10. Viewer (beginner editing)

```
 [ your character, orbit camera ]          view: side | front | top
        o  <- drag handles (hands, feet, hips, chest, head, weapon tip)
       /|\    🔒 pin toggle on hands/feet
       / \    COM dot + support area on floor (red when off balance)
 |--◆----◆--●--◆---------◆|  ◀ ▶ ⏯ speed   Undo Redo   Add to message   Send
 note: [ punch too slow here ............ ]
```

- **Drag posing (default)**: drag a handle; the server solves IK and returns the pose
  (~30 updates/s over WebSocket, localhost latency is fine). **Auto-balance** toggle: hips
  shift so the body stays balanced while you drag ("Cascadeur-lite").
- **Advanced**: click a bone → rotate gizmo (TransformControls). Off by default.
- Timeline: keys as diamonds; drag a key to retime; onion-skin ghosts of prev/next key;
  motion trail for hands/weapon tip (shows arcs).
- **Undo/redo**: one shared history. Each AI tool call is one undo step, each finished
  drag is one step.
- **Feedback basket**: on a frame, **Add to message** stores only the *net* difference
  between the AI's version and the user's current version of that frame (as §7 command
  lines, e.g. `f6 rhand at fwd 0.62 up 1.40 (was fwd 0.70 up 1.45)`), plus an optional
  note. Not the drag history. Multiple frames can be added; **Send** queues them all.
  The user's change stays applied.
- MCP servers can't start an AI turn, so after **Send** the viewer shows: "Now tell your AI:
  *check feedback*" with a copy button. The AI calls `feedback`.

## 11. Export

- GLB: original mesh + skin, untouched, with new animations appended (one per clip).
- Channels: rotation for mapped bones, translation for hips. **Baked** every frame at clip
  fps, `LINEAR` interpolation — safest across engines.
- **In place by default** (author's choice): hips horizontal travel is removed on export, so
  game code moves the character (standard for networked PvP). Export flag `root_motion`
  keeps the travel instead. Vertical hips motion (crouch, jump) is always kept.
- Clips are authored *with* travel; the viewer has a **Show travel** toggle (on = character
  moves across the floor, off = plays in place, as exported). `slide` and `ends` checks
  measure in the authored (traveling) space.
- Events (`hit` etc.) in `animation.extras` as `{"events":[{"name":"hit","time":0.3}]}`.
  three.js copies these to `AnimationClip.userData` (verified in GLTFLoader). Builder must
  verify Godot 4 and Blender import behavior and document it.
- Can also export on the built-in model for users without their own character.

## 12. Security

- Viewer binds `127.0.0.1` only; random per-session token in the URL; reject WebSocket
  upgrades without the token or with a foreign `Origin` (stops random websites driving it).
- File access limited to paths the AI passes for load/export; never overwrite the source
  GLB (export to a new path, refuse to overwrite unless `force`).
- Validate every parsed GLB (bounds on bone count, buffer sizes) — it's untrusted input.

## 13. Testing and accuracy proof

- Unit tests for IK (reach, pole direction, unreachable targets clamp), each check (known
  good/bad fixtures), command parser (every command, error messages).
- Golden clips: a jab, a heavy overhead swing, a kick — authored via commands, must pass
  all checks.
- Export validation in CI: Khronos glTF-Validator (zero errors); load in three.js
  GLTFLoader (headless Node); Blender CLI import when available.
- Token budget test: script that records tool schema size + a scripted session's I/O size;
  fails CI if over the §2 targets.

## 14. Distribution

- Prebuilt binaries (Windows/macOS/Linux) on GitHub Releases + `cargo install`.
- README: 20-second demo GIF, copy-paste config for Claude Code, opencode, Codex, Cursor,
  Gemini CLI.

## 15. Room for later (designed for, not built)

- **2D / 2.5D / pixel art**: render 3D clips to sprite sheets from a fixed camera
  (the Dead Cells / Hades method); pixel-art pass = low-res render + palette. Reuses all of v1.
- **Mesh modeling**: new module beside `core`; the project file and viewer stay.
- Full-mesh preview images (Bevy headless or Blender) as an optional extra.
- Non-humanoid rigs: the standard skeleton and effector list become a per-template table
  (biped now; quadruped, creature later), so the core doesn't assume two arms and two legs.
- Mirror clip (left↔right), physics pass, optional ML motion plugin.

## 16. Left to the builder

Exact rmcp/gltf-json write APIs; IK solver internals; segment-mass and joint-limit tables
(use standard biomechanics tables); default thresholds tuning; viewer styling; port
choice; release tooling.
