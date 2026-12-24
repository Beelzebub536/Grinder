# Grinder Viewer + Built-in Model (Plan 2) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans (the user chose inline execution; subagents only for the final review). Steps use checkbox (`- [ ]`) syntax.

**Goal:** A browser viewer where a beginner sees the AI's animation on the real character, drags hands/feet to fix a frame, undoes, and sends frame fixes back to the AI; plus a bundled CC0 mannequin for `rig builtin`.

**Architecture:** The MCP process keeps one `Session` (project + undo/redo + the AI's last version of each clip + feedback inbox) behind `Arc<Mutex<_>>`. The `viewer` tool starts an axum server on `127.0.0.1:<random port>` serving an embedded three.js page; page ↔ server talk JSON over one WebSocket. All math (IK, balance, diffs) stays in Rust (`core/edit.rs`); the page only draws and sends drags.

**Tech Stack:** existing crate + `axum` 0.8 (`ws`), `tokio::sync::broadcast`, `getrandom` (already in the tree via rmcp/uuid); three.js r180 files vendored from `tests/js/node_modules/three` (MIT). Dev: `tokio-tungstenite` for the WebSocket test, `@gltf-transform/core` + `functions` (npm, dev only) to trim the mannequin.

**Spec:** `docs/spec.md` §10 (viewer), §12 (security), §8 (builtin model)

## Global Constraints

- Viewer binds `127.0.0.1` only, random port; random 128-bit token in the URL (`?t=`); every request must carry `Host: 127.0.0.1:<port>` or `localhost:<port>`; `/`, `/model`, `/ws` need the token; `/ws` also needs `Origin: http://127.0.0.1:<port>` (or `http://localhost:<port>`). Anything else → 403.
- No CDN, works offline: all page files embedded with `include_bytes!`.
- Drags preview at most once per animation frame; the server solves IK; a finished drag or gizmo turn is one undo step; each mutating AI tool call is one undo step. History cap 100.
- Feedback carries only the net difference between the AI's version of a frame and the user's current version, never drag history.
- Beginner defaults: drag mode with feet held (grounded or pinned feet stay put), auto-balance on, rotate gizmo off.
- Built-in model is the CC0 Quaternius UAL mannequin with its license text bundled; animations stripped.
- Existing tests keep passing; tool schemas stay < 1.5k tokens total.

## Review Focus

1. Hostile web page on the same machine trying to drive the viewer (wrong Origin, no token, DNS-rebinding Host) → 403, no state change. Test in Task 3.
2. Drag on a rig missing a limb or on a frame past the clip end → error reply, no panic, session survives. Test in Task 2.
3. Undo after an AI `pose` call restores the clip exactly; redo re-applies; a new edit clears redo. Test in Task 1.
4. Viewer edits while the AI also calls tools → both see one consistent state (single mutex; viewer gets a fresh `state` after every change). Test in Task 3 (AI call → ws receives state).
5. Compressed game models (meshopt/webp) display in the page (MeshoptDecoder wired). Checked in Task 4 with `fighter.glb`.

---

### Task 1: Session (undo/redo, AI version, inbox)

**Files:** Create `src/core/session.rs`; Modify `src/core/mod.rs`, `src/mcp.rs`; Test `tests/session.rs`

**Interfaces:**
- `pub struct Session { pub p: Project, pub ai: BTreeMap<String, Clip>, pub inbox: Vec<String>, undo: Vec<Project>, redo: Vec<Project> }` (`Default`)
- `Session::commit(&mut self, before: Project)` — push `before` (cap 100), clear redo.
- `Session::undo(&mut self) -> bool`, `Session::redo(&mut self) -> bool` — swap `p` (keeping `p.rig`).
- `Session::can_undo/can_redo(&self) -> bool`.
- `Grinder` holds `state: Arc<Mutex<Session>>`, `changed: broadcast::Sender<()>`; `with` passes `&mut s.p` (read-only uses); new `mutate(&self, ai: bool, f)` clones `p` before, runs `f` (panic-safe), on Ok commits the clone, sets `s.ai = p.clips.clone()` when `ai`, sends `changed`. `pose`, `clip use/delete/rename`, `rig map` use `mutate(true, …)`; `rig load` resets the session.

- [ ] Failing tests: `undo_restores_after_ai_pose`, `redo_reapplies_and_new_edit_clears_redo`, `history_capped_at_100`, `ai_version_tracks_ai_calls_only` (via `Grinder` methods + a `Grinder::session_for_test()` accessor).
- [ ] Implement; `cargo test` all green; commit.

### Task 2: Edit operations (`core/edit.rs`)

**Files:** Create `src/core/edit.rs`; Modify `src/core/checks.rs` (expose `support(rig, w) -> Vec<Vec2>`, `outside`, `com` as `pub`); Test `tests/edit.rs`

**Interfaces:**
- `pub fn drag(rig: &Rig, clip: &Clip, f: u32, eff: Effector, target: Vec3, balance: bool) -> Result<Pose, String>` — start = `clip.sample(f)`; goals = `At(eff, target)` + `At(foot, current)` for every other foot that is grounded (≤ 2 cm above rest) or pinned at `f`; balance: up to 4 rounds shifting hips horizontally toward the support polygon when COM is > 0.5 cm outside, re-solving the same goals. Errors: `f99 past clip end (len 24)`, `<eff> is not on this rig`.
- `pub fn set_key(clip: &mut Clip, f: u32, pose: Pose)` — key at `f`, `edited = true`, goal text `edited in viewer`.
- `pub fn rotate(rig, clip, f, std: Std, local: Quat) -> Result<Pose, String>`.
- `pub fn toggle_pin(clip: &mut Clip, eff: Effector)` — remove all pins of `eff`, or pin it over `0..=len`.
- `pub fn retime(clip: &mut Clip, from: u32, to: u32) -> Result<(), String>` — moves key (and its ease); errors on missing key, occupied target, past end.
- `pub fn diff(rig, ai: Option<&Clip>, cur: &Clip, f: u32) -> String` — one line per effector moved > 1 cm: `f6: rhand at fwd 0.62 up 1.40 right 0.05 (was fwd 0.70 up 1.45 right 0.05)`; one line per bone of {hips, spine, chest, neck, head, l_hand, r_hand, l_foot, r_foot} turned > 8°: `f6: chest turned yaw 12 pitch -5 roll 0 (vs your version)`; nothing → `f6: no change`.
- `pub fn frame_data(rig, clip) -> serde_json::Value` — `{nodes[21], hipsNode, rot[f][21][4], hips[f][3], hipsInPlace[f][3], joints[f][21][3]|null, tip[f][3]|null, com[f][3], out[f]}`; in-place hips reuse the export's travel removal (move it to `pub fn inplace_hips(rig, poses) -> Vec<Vec3>` in `export.rs`).

- [ ] Failing tests: `drag_moves_hand_and_keeps_feet`, `drag_hips_keeps_grounded_feet`, `balance_pulls_com_back_inside`, `drag_errors_past_end_and_missing_limb`, `rotate_sets_local`, `toggle_pin_round_trip`, `retime_moves_key_and_rejects_collisions`, `diff_lists_moves_and_no_change`, `frame_data_shapes`.
- [ ] Implement; tests green; commit.

### Task 3: Viewer server + `viewer` / `feedback` tools

**Files:** Create `src/viewer.rs`, `viewer/index.html`, `viewer/app.js` (stub that connects), `viewer/vendor/…` (three.module.min.js, three.core.min.js, addons/loaders/GLTFLoader.js, addons/utils/BufferGeometryUtils.js, addons/controls/OrbitControls.js, addons/controls/TransformControls.js, addons/libs/meshopt_decoder.module.js, LICENSE); Modify `Cargo.toml` (axum `ws`, getrandom, dev tokio-tungstenite), `src/mcp.rs`, `src/lib.rs`; Test `tests/viewer.rs`

**Interfaces:**
- `pub async fn start(state: Arc<Mutex<Session>>, changed: broadcast::Sender<()>) -> std::io::Result<String>` → `http://127.0.0.1:<port>/?t=<token>`.
- Routes: `/` (token), `/app.js`, `/vendor/*path` (static, no token), `/model` (token; the rig's source bytes), `/ws` (token + Origin). Host check on all.
- WS server→client: `{"t":"state", clip, clips, len, fps, keys, edited, events, pins, weapon, frame:{fwd,up,right,origin}, height, undo, redo, inbox, ...frame_data}` on connect and after every change; `{"t":"preview", f, rot, hips, joints}`; `{"t":"added", f, text}`; `{"t":"error", msg}`.
- WS client→server: `drag{f,eff,p,bal}` → preview; `drop{f,eff,p,bal}`, `rotate{f,std,q}`, `pin{eff}`, `retime{from,to}`, `undo`, `redo`, `clip{name}` → mutate + broadcast; `add{f}` → added; `send{items,note}` → inbox + broadcast.
- Tools: `viewer` (async; starts once, returns URL; error if no rig), `feedback` (returns inbox joined by newlines and clears it; `no feedback yet` when empty). Descriptions short.

- [ ] Failing tests (tokio): `rejects_missing_token_and_bad_host`, `ws_rejects_foreign_origin`, `ws_sends_state_then_updates_after_ai_pose`, `drop_commits_and_feedback_tool_reads_inbox`, `schemas_within_budget` (existing) still passes.
- [ ] Implement; tests green; commit.

### Task 4: The page (`viewer/app.js`, `index.html`)

- Scene: renderer, studio light, floor grid, OrbitControls; camera buttons Side / Front / Top from the character frame.
- Model: GLTFLoader + MeshoptDecoder from `/model?t=`; map node index → Object3D via `parser.associations`; each tick apply `rot`/`hips` (or `hipsInPlace` when **Show travel** is off) of the current frame.
- Handles: spheres at `joints` of hands, feet, hips, chest, head (+ weapon tip); pointer-drag on a camera-facing plane; send `drag` per animation frame, `drop` on release; orbit disabled while dragging. Pin buttons (🔒) for hands/feet.
- Timeline: frame ticks, key diamonds (edited keys tinted), drag a diamond to retime, playhead scrub, ◀ ▶ ⏯, speed 0.25×–1×; Space/←/→ shortcuts.
- Overlays: COM dot on the floor (green / red when `out` > 3 cm), onion-skin stick figures of previous/next key, optional motion trails for hands/feet/tip.
- Advanced toggle: click a handle → TransformControls rotate on that bone; on release send `rotate`.
- Undo / Redo buttons + Ctrl+Z / Ctrl+Shift+Z. **Add to message** (adds current frame's diff to a basket list with ✕), note box, **Send** → shows "Now tell your AI: *check feedback*" with a copy button.
- [ ] Manual test in the in-app browser with the Xbot and `fighter.glb` copies: model shows, plays, drag a hand → preview → drop → state updates, undo works, add+send → `feedback` tool returns the lines. Screenshot for the README.
- [ ] Commit.

### Task 5: Built-in mannequin

**Files:** Create `assets/mannequin.glb`, `assets/LICENSE-mannequin.txt`, `tests/js/make-mannequin.mjs`; Modify `src/mcp.rs`, `README.md`; Test in `tests/mcp.rs`

- `make-mannequin.mjs`: read `UAL1_Standard.glb`, dispose all animations, `prune()`, write `assets/mannequin.glb`.
- `rig builtin`: write the embedded bytes to `<data dir>/builtin/mannequin.glb` when missing or different, then load it like `load`. Description lists `builtin` again.
- [ ] Failing test `builtin_loads_mannequin` (`65 bones, mapped 21/21`); implement; green; commit.

### Task 6: Docs, review, release

- README: viewer section with screenshot, `viewer` / `feedback` / `rig builtin` in the tools table, "Coming next" updated. CI green.
- Fresh-reviewer review (subagent) of the branch; fix Critical/Important with tests.
- Tag `v0.2.0`; confirm release assets.
