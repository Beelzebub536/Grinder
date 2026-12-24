# Grinder Core (Plan 1 of 2) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A headless Rust MCP server that loads a humanoid GLB, lets an AI author attack clips with goal commands, checks them numerically, draws a contact sheet, and exports a GLB that works in three.js, Godot and Blender.

**Architecture:** One crate `grinder`. `src/core/*` holds all math and file logic with no MCP knowledge; `src/mcp.rs` wraps it as 7 rmcp tools over stdio, each taking one string argument. State is one `Project` behind `Arc<Mutex<_>>`, saved as `<model>.grinder.json` after every change. Plan 2 adds the browser viewer, undo log, auto-balance, and the `viewer` + `feedback` tools.

**Tech Stack:** Rust 1.99 (edition 2024), rmcp 3, tokio, gltf 1.4 + gltf-json, glam, tiny-skia, serde/serde_json, base64, anyhow. Node 26 + three (dev only, CI load test).

**Spec:** `docs/spec.md`

## Global Constraints

- License: dual `MIT OR Apache-2.0`; files `LICENSE-MIT`, `LICENSE-APACHE`. Bundled art must be CC0.
- No GPU, no Blender, no network access at runtime.
- rmcp: `rmcp = { version = "3", default-features = false, features = ["base64", "macros", "server", "transport-io"] }`.
- Every tool reply is plain terse text; numbers in cm and degrees, rounded to integers; checks print failures only.
- All tool schemas together < 1.5k tokens (measured as JSON chars / 4 < 6000). Authoring + checking one attack < 10k tokens of tool I/O.
- Must work for clients without image support: no feature depends on the contact sheet.
- Coordinates shown to the AI use only `fwd/back`, `up/down`, `left/right` (character's own sides), meters in, cm out. Order in output: `fwd,up,right`.
- Never overwrite the source GLB; refuse to overwrite any existing export file unless `force`.
- Untrusted GLB limits: file ≤ 256 MiB, bones ≤ 1024; a model with no skin is an error: `model has no skeleton — rig it first (e.g. Mesh2Motion)`.
- Default fps 30. Export is baked every frame, `LINEAR` interpolation.
- Export is in place by default; `root_motion` flag keeps travel; vertical hips motion is always kept.
- No naming rules for any single character pack (only Mixamo, Unreal, Rigify, VRM, standard); rig failures are fixed in the general path.
- Commit after every task (`git commit` with the attribution line from the session rules).

## Review Focus

1. **Rig in centimeters / scaled armature** (Mixamo→GLB often has a 0.01-scaled root and positions ×100): height must still come out in meters and commands must behave identically. Test in Task 2.
2. **Unreachable IK target** (hand 3 m away): limb points straight at it, reply warns `rhand out of reach by 1.8m at f6`, no NaN anywhere. Test in Task 5.
3. **Bad command in a multi-line `pose` call** (typo, frame past clip end, no rig loaded): the whole call is rejected with one line naming the bad token and the nearest valid one; project state is unchanged. Test in Task 8.
4. **Rig missing standard bones** (no toes, no neck, extra finger bones): load and author still work; checks that need a missing bone print `skip <check>: no <bone>` instead of panicking. Tests in Tasks 3 and 9.
5. **Quaternion sign flips when baking** (q and −q are the same rotation but interpolate the long way): baked keys must stay in one hemisphere so engines don't spin a limb 360°. Test in Task 12.

---

## File structure

```
Cargo.toml  LICENSE-MIT  LICENSE-APACHE  README.md  .github/workflows/ci.yml
src/main.rs            stdio entry
src/lib.rs             pub mod core; pub mod mcp;
src/mcp.rs             7 tools, string args → core calls → text/image
src/core/mod.rs
src/core/skeleton.rs   Std enum, Bone, Skeleton, Transform, forward kinematics
src/core/rig.rs        load_glb, Rig, validation, height
src/core/automap.rs    naming rule sets, position fallback, Mapping
src/core/frame.rs      CharFrame (fwd/up/right), Vec3 <-> fwd/up/right
src/core/ik.rs         two-bone IK, spine, direction goals
src/core/clip.rs       Clip, Key, Pin, Ease, sampling
src/core/project.rs    Project, built-in poses, save/load json
src/core/cmd.rs        command language parser
src/core/apply.rs      applies parsed commands to a Project
src/core/checks.rs     9 checks + report formatting
src/core/inspect.rs    numeric query output
src/core/sheet.rs      contact sheet PNG
src/core/export.rs     GLB writer
tests/common/mod.rs    build_test_humanoid() fixture GLB
tests/*.rs             one file per task
tests/golden/*.txt     jab, overhead, kick command scripts
tests/js/              three.js load test (package.json, load.mjs)
```

---

### Task 1: Scaffold + skeleton + forward kinematics

**Files:**
- Create: `Cargo.toml`, `LICENSE-MIT`, `LICENSE-APACHE`, `README.md` (one paragraph + "work in progress"), `.gitignore`, `src/main.rs` (empty `fn main` for now), `src/lib.rs`, `src/core/mod.rs`, `src/core/skeleton.rs`
- Test: `tests/skeleton.rs`

**Interfaces:**
- Produces:
  - `pub enum Std` with 21 variants in this order: `Hips, Spine, Chest, Neck, Head, LShoulder, LUpperArm, LForeArm, LHand, RShoulder, RUpperArm, RForeArm, RHand, LThigh, LShin, LFoot, LToe, RThigh, RShin, RFoot, RToe`; `Std::ALL: [Std; 21]`. No weapon variant (the weapon is virtual).
  - `Std::name(self) -> &'static str` (`"hips"`, `"l_upperarm"`, …, snake_case with `l_`/`r_`), `Std::parse(&str) -> Option<Std>`, `Std::parent(self) -> Option<Std>` (Spine→Hips, Chest→Spine, Neck→Chest, Head→Neck, LShoulder→Chest, LUpperArm→LShoulder, LForeArm→LUpperArm, LHand→LForeArm, LThigh→Hips, LShin→LThigh, LFoot→LShin, LToe→LFoot; mirror for R).
  - `#[derive(Clone, Copy, Serialize, Deserialize)] pub struct Transform { pub t: Vec3, pub r: Quat, pub s: Vec3 }` with `Transform::IDENTITY`, `to_affine(&self) -> Affine3A`.
  - `pub struct Bone { pub name: String, pub parent: Option<usize>, pub rest: Transform }`
  - `pub struct Skeleton { pub bones: Vec<Bone>, pub root_world: Affine3A }` — bones sorted so parents come before children; `root_world` = world transform of the armature's parent nodes (carries scale).
  - `Skeleton::world(&self, local_rot: &[Quat], hips_t: Option<(usize, Vec3)>) -> Vec<Affine3A>` — local transform = rest with rotation replaced by `local_rot[i]`, translation of bone `hips_t.0` replaced by `hips_t.1`.
  - `#[derive(Clone, Serialize, Deserialize)] pub struct Pose { pub rot: Vec<Quat>, pub hips_t: Vec3 }`

- [ ] **Step 1: `git init`, write Cargo.toml**

Dependencies: rmcp (per Global Constraints), `tokio = { version = "1", features = ["rt-multi-thread", "macros", "io-std", "sync"] }`, `gltf = { version = "1.4", features = ["extras", "names"] }`, `gltf-json = { version = "1.4", features = ["extras", "names"] }`, `glam = { version = "0.30", features = ["serde"] }` (use latest 0.x on crates.io), `tiny-skia = "0.11"` (latest), `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`, `schemars = "1"` (match the version rmcp 3 uses; check `cargo tree`), `base64 = "0.22"`, `anyhow = "1"`. `license = "MIT OR Apache-2.0"`.

- [ ] **Step 2: Write failing tests**

```rust
#[test] fn std_names_round_trip() { for s in Std::ALL { assert_eq!(Std::parse(s.name()), Some(s)); } }
#[test] fn std_parent_chain_reaches_hips() { let mut s = Std::LToe; let mut n = 0; while let Some(p) = s.parent() { s = p; n += 1; } assert_eq!((s, n), (Std::Hips, 4)); }
#[test] fn fk_two_bone_chain() {
    // bone0 at origin, bone1 1m up (+Y) from bone0; rotate bone0 90° about Z → bone1 world at (-1,0,0)
    let sk = Skeleton { bones: vec![
        Bone { name: "a".into(), parent: None, rest: Transform::IDENTITY },
        Bone { name: "b".into(), parent: Some(0), rest: Transform { t: Vec3::Y, ..Transform::IDENTITY } } ],
        root_world: Affine3A::IDENTITY };
    let w = sk.world(&[Quat::from_rotation_z(FRAC_PI_2), Quat::IDENTITY], None);
    assert!(w[1].translation.abs_diff_eq(Vec3A::new(-1.0, 0.0, 0.0), 1e-5));
}
```

- [ ] **Step 3: Run `cargo test --test skeleton`** — Expected: FAIL (items not defined).
- [ ] **Step 4: Implement `src/core/skeleton.rs`** to the Interfaces above.
- [ ] **Step 5: Run `cargo test --test skeleton`** — Expected: 3 passed.
- [ ] **Step 6: Commit** `git add -A && git commit -m "scaffold crate, skeleton and FK"`

---

### Task 2: GLB loading + test fixture

**Files:**
- Create: `src/core/rig.rs`, `tests/common/mod.rs`
- Test: `tests/rig.rs`

**Interfaces:**
- Consumes: `Skeleton`, `Bone`, `Transform`.
- Produces:
  - `pub struct Rig { pub skeleton: Skeleton, pub map: Mapping, pub frame: CharFrame, pub height: f32, pub source: PathBuf, pub doc: gltf_json::Root, pub bin: Vec<u8>, pub bone_node: Vec<usize> }` (`Mapping`/`CharFrame` filled in Tasks 3/4; until then use `Mapping::default()` and `CharFrame::default()` stubs created in those files now as empty structs).
  - `pub fn load_glb(path: &Path) -> anyhow::Result<Rig>` — validation per Global Constraints; if several skins, use the one with most joints; bones = skin joints in parent-first order; `root_world` from the nodes above the skin's top joint.
  - `pub fn rest_world(&self) -> Vec<Affine3A>` on `Rig` (all rest rotations).
  - Fixture: `pub fn build_test_humanoid(naming: Naming, scale: f32) -> Vec<u8>` in `tests/common/mod.rs`, `pub enum Naming { Standard, Mixamo, Unreal, Gibberish }`. Builds a 1.80 m T-pose humanoid (one triangle mesh, skin with the 21 standard joints + 2 finger joints on the left hand), facing +Z, Y up. If `scale != 1.0`, wraps the skeleton in a parent node with scale `scale` and multiplies joint translations by `1/scale`. Joint rest positions in meters (world, scale 1): hips (0,0.95,0), spine (0,1.05,0), chest (0,1.25,0), neck (0,1.50,0), head (0,1.60,0), l_shoulder (0.05,1.45,0), l_upperarm (0.18,1.45,0), l_forearm (0.45,1.45,0), l_hand (0.70,1.45,0), l_thigh (0.10,0.92,0), l_shin (0.10,0.50,0), l_foot (0.10,0.08,0), l_toe (0.10,0.0,0.14); right side mirrors x. Fixture height = head top 1.80 (add a `head_end` joint at (0,1.80,0) as child of head).
  - Height = max joint world Y minus min joint world Y in rest, in meters (world scale applied).

- [ ] **Step 1: Write failing tests**

```rust
#[test] fn loads_fixture_bones_and_height() {
    let p = write_tmp(build_test_humanoid(Naming::Standard, 1.0));
    let r = load_glb(&p).unwrap();
    assert_eq!(r.skeleton.bones.len(), 24); // 21 + 2 fingers + head_end
    assert!((r.height - 1.80).abs() < 0.01);
}
#[test] fn scaled_armature_height_in_meters() {
    let r = load_glb(&write_tmp(build_test_humanoid(Naming::Mixamo, 0.01))).unwrap();
    assert!((r.height - 1.80).abs() < 0.01);
}
#[test] fn rejects_model_without_skin() { /* glb with a mesh, no skin */ let e = load_glb(&p).unwrap_err().to_string(); assert!(e.contains("no skeleton")); }
#[test] fn rejects_too_many_bones() { /* fixture variant with 1025 joints */ assert!(load_glb(&p).is_err()); }
#[test] fn parents_precede_children() { for (i, b) in r.skeleton.bones.iter().enumerate() { if let Some(p) = b.parent { assert!(p < i) } } }
```

- [ ] **Step 2: Run `cargo test --test rig`** — Expected: FAIL.
- [ ] **Step 3: Implement fixture builder** (writes glTF JSON via `gltf_json::Root` + one binary buffer, packs GLB container: 12-byte header, JSON chunk padded with spaces, BIN chunk padded with zeros). Put the GLB packing function in `src/core/export.rs` as `pub fn pack_glb(json: &[u8], bin: &[u8]) -> Vec<u8>` so Task 12 reuses it.
- [ ] **Step 4: Implement `load_glb`** using `gltf::Gltf::from_slice` for parsing + `gltf::Gltf::blob` for BIN; keep `doc` as the `gltf_json::Root` for export.
- [ ] **Step 5: Run `cargo test --test rig`** — Expected: 5 passed.
- [ ] **Step 6: Commit** `"load GLB rigs with validation"`

---

### Task 3: Auto-mapping joints

**Files:**
- Create: `src/core/automap.rs`, `examples/bones.rs` (prints `index name parent world_pos` for a GLB)
- Test: `tests/automap.rs`

**Interfaces:**
- Consumes: `Rig`, `Std`, `load_glb`.
- Produces:
  - `#[derive(Default, Clone, Serialize, Deserialize)] pub struct Mapping { pub by_std: [Option<usize>; 21] }` with `get(Std) -> Option<usize>`, `set(Std, usize)`, `unmapped(&self) -> Vec<Std>`.
  - `pub fn automap(skeleton: &Skeleton, doc: &gltf_json::Root) -> Mapping` — order: VRM extension (`VRMC_vrm.humanoid.humanBones` or VRM 0.x `VRM.humanoid.humanBones`) if present, else name rules (first rule set matching ≥ 12 bones wins), then position fallback for remaining.
  - `pub fn describe_unmapped(rig: &Rig) -> String` — one line per unmapped skeleton bone that could be a standard bone: `? <name> (<fwd>,<up>,<right> cm) parent <parent name>`.
- Name rule sets (case-insensitive, strip prefix before `:`):
  - **Mixamo**: Hips, Spine, Spine1→chest (if Spine2 exists, Spine2→chest, Spine1 unmapped), Neck, Head, LeftShoulder, LeftArm, LeftForeArm, LeftHand, LeftUpLeg, LeftLeg, LeftFoot, LeftToeBase (+Right*).
  - **Unreal**: pelvis, spine_01, spine_03 (or highest spine_NN)→chest, neck_01, head, clavicle_l, upperarm_l, lowerarm_l, hand_l, thigh_l, calf_l, foot_l, ball_l (+_r).
  - **Rigify**: DEF-spine→hips, DEF-spine.001→spine, DEF-spine.003→chest, DEF-spine.004→neck, DEF-spine.006→head, DEF-shoulder.L, DEF-upper_arm.L, DEF-forearm.L, DEF-hand.L, DEF-thigh.L, DEF-shin.L, DEF-foot.L, DEF-toe.L (+.R).
  - **Standard**: `Std::name()`.
  - **Position fallback** (for anything still unmapped): hips = root-most bone with ≥ 3 children chains; legs = the two chains going down from hips, arms = the two chains branching from the spine above 60% height; side from sign of `right` coordinate; chain order assigns thigh/shin/foot/toe and shoulder/upperarm/forearm/hand by depth.

- [ ] **Step 1: Write failing tests**

```rust
#[test] fn maps_standard_names_fully() { assert!(automap_fixture(Naming::Standard).unmapped().is_empty()); }
#[test] fn maps_mixamo_names_fully() { assert!(automap_fixture(Naming::Mixamo).unmapped().is_empty()); }
#[test] fn maps_unreal_names_fully() { assert!(automap_fixture(Naming::Unreal).unmapped().is_empty()); }
#[test] fn gibberish_names_fall_back_to_positions() {
    let m = automap_fixture(Naming::Gibberish);
    assert_eq!(m.get(Std::LHand).map(|i| bone_x(i) > 0.0), Some(true)); // left = +X in fixture
    assert!(m.get(Std::Hips).is_some() && m.get(Std::RToe).is_some());
}
#[test] fn missing_toes_still_maps_rest() { /* fixture without toe joints */ assert_eq!(m.unmapped(), vec![Std::LToe, Std::RToe]); }
#[test] fn describe_unmapped_format() { assert!(describe_unmapped(&rig).lines().all(|l| l.starts_with("? ") && l.contains(" parent "))); }
```

- [ ] **Step 2: Run `cargo test --test automap`** — Expected: FAIL.
- [ ] **Step 3: Implement `automap` and `describe_unmapped`**; call `automap` from `load_glb`.
- [ ] **Step 4: Run `cargo test --test automap`** — Expected: 6 passed.
- [ ] **Step 5: Commit** `"auto-map humanoid joints"`

---

### Task 4: Character frame

**Files:**
- Create: `src/core/frame.rs`
- Test: `tests/frame.rs`

**Interfaces:**
- Produces:
  - `#[derive(Clone, Copy, Default, Serialize, Deserialize)] pub struct CharFrame { pub fwd: Vec3, pub up: Vec3, pub right: Vec3, pub origin: Vec3 }` (world space, unit vectors).
  - `pub fn detect(rig_rest_world: &[Affine3A], map: &Mapping) -> CharFrame` — `up` = +Y; `fwd` = horizontal part of (toe − foot), averaged over both feet, normalized; if toes missing, fall back to +Z; `right = fwd × up` (right-handed: with fwd=+Z, up=+Y → right = −X); `origin` = midpoint of the two feet projected to y = min(foot, toe) rest height.
  - `CharFrame::to_world(&self, fwd: f32, up: f32, right: f32) -> Vec3` (meters, relative to origin), `CharFrame::from_world(&self, p: Vec3) -> (f32, f32, f32)`, `CharFrame::rot(&self, yaw: f32, pitch: f32, roll: f32) -> Quat` (degrees; yaw about up, pitch about right, roll about fwd; applied yaw·pitch·roll).

- [ ] **Step 1: Failing tests**

```rust
#[test] fn fixture_faces_plus_z() { let f = frame_of(Naming::Standard); assert!(f.fwd.abs_diff_eq(Vec3::Z, 1e-3) && f.right.abs_diff_eq(-Vec3::X, 1e-3)); }
#[test] fn rig_facing_minus_z_detected() { /* fixture rotated 180° about Y via parent node */ assert!(f.fwd.abs_diff_eq(-Vec3::Z, 1e-3)); }
#[test] fn round_trip_coords() { let p = f.to_world(0.7, 1.45, 0.1); let (a,b,c) = f.from_world(p); assert!((a-0.7).abs()<1e-5 && (b-1.45).abs()<1e-5 && (c-0.1).abs()<1e-5); }
#[test] fn left_hand_has_negative_right() { assert!(f.from_world(left_hand_rest_pos).2 < 0.0); }
```

- [ ] **Step 2: Run** `cargo test --test frame` — FAIL. **Step 3: Implement**; call `detect` in `load_glb`. **Step 4: Run** — 4 passed. **Step 5: Commit** `"character frame"`

---

### Task 5: IK solver

**Files:**
- Create: `src/core/ik.rs`
- Test: `tests/ik.rs`

**Interfaces:**
- Consumes: `Rig`, `Pose`, `CharFrame`, `Mapping`.
- Produces:
  - `pub enum Effector { Hips, Chest, Head, LHand, RHand, LFoot, RFoot, WeaponTip }` with `parse(&str)` (`hips chest head lhand rhand lfoot rfoot weapon_tip`) and `name()`.
  - `pub enum Goal { At(Effector, Vec3 /*world*/), Pole(Std /*LShin|RShin|LForeArm|RForeArm*/, Vec3 /*world dir*/), Face(Side, Vec3 /*world dir, palm/fist normal*/), WeaponAim(Vec3) , Rot(Std, Quat /*char-frame delta vs rest*/) }`, `pub enum Side { L, R }`.
  - `pub struct Weapon { pub hand: Side, pub length: f32 }` — blade along the hand bone's forward axis (hand bone direction = hand − forearm), tip = hand + dir·length.
  - `pub fn solve(rig: &Rig, start: &Pose, goals: &[Goal], weapon: Option<&Weapon>) -> (Pose, Vec<String /*warnings*/>)`.
- Algorithm (order matters): 1) `Rot` goals (FK) applied as `rest_local * delta` mapped into the bone's parent space; 2) `At(Hips)` sets `hips_t`; 3) `At(Chest)`: rotate Spine and Chest equally (half the needed rotation each) to aim chest at target; 4) `At(Head)`: rotate Neck; 5) limbs (`LHand/RHand/LFoot/RFoot`, `WeaponTip` → solve the hand for `tip − dir·length`): analytic two-bone (law of cosines) in the plane given by the `Pole` goal or, if absent, the default pole (knees → fwd, elbows → back·0.5 + down·0.5); out of reach → straighten toward target and push warning `"<eff> out of reach by <m>m"` (frame added by caller); 6) `Face`/`WeaponAim` rotate the hand bone only.

- [ ] **Step 1: Failing tests** (fixture rig, rest pose start)

```rust
#[test] fn hand_reaches_target() { let t = f.to_world(0.5, 1.3, 0.2); let (p, w) = solve(&r, &rest, &[Goal::At(Effector::RHand, t)], None); assert!(w.is_empty()); assert!(world_of(&r,&p,Std::RHand).distance(t) < 0.005); }
#[test] fn foot_reaches_target_knee_forward() { /* lfoot target 0.3 up; knee joint ends with fwd coord > foot's fwd coord */ }
#[test] fn unreachable_clamps_and_warns() { let (p, w) = solve(&r, &rest, &[Goal::At(Effector::RHand, f.to_world(3.0, 1.4, 0.0))], None); assert!(w[0].starts_with("rhand out of reach by")); assert!(p.rot.iter().all(|q| q.is_finite())); }
#[test] fn pole_flips_elbow() { /* relbow aim up vs aim down → elbow world up-coord differs in sign relative to shoulder–hand line */ }
#[test] fn rot_goal_yaw_hips() { /* Rot(Hips, f.rot(-25,0,0)) → hips fwd axis rotated -25° about up, ±0.5° */ }
#[test] fn weapon_tip_reaches_target() { let wpn = Weapon { hand: Side::R, length: 0.9 }; /* WeaponTip target → computed tip within 1 cm */ }
#[test] fn bone_lengths_preserved() { /* after any solve, every mapped bone's distance to its parent equals rest ±1e-4 */ }
```

- [ ] **Step 2: Run** `cargo test --test ik` — FAIL. **Step 3: Implement.** **Step 4: Run** — 7 passed. **Step 5: Commit** `"IK solver"`

---

### Task 6: Clip model + sampling + project file

**Files:**
- Create: `src/core/clip.rs`, `src/core/project.rs`
- Test: `tests/clip.rs`

**Interfaces:**
- Consumes: `Pose`, `Rig`, `ik::solve`, `Effector`, `Weapon`.
- Produces:
  - `#[derive(Serialize, Deserialize, Clone, Copy, Default)] pub enum Ease { #[default] InOut, In, Out, Linear, Step }` — In = slow start (t²), Out = slow end (1−(1−t)²), InOut = smoothstep.
  - `pub struct Key { pub pose: Pose, pub goals: Vec<String>, pub edited: bool }`
  - `pub struct Pin { pub eff: Effector, pub from: u32, pub to: u32 }` — locks the effector's world position to where it is at `from` (sampled without pins).
  - `pub struct Clip { pub name: String, pub fps: u32, pub len: u32, pub keys: BTreeMap<u32, Key>, pub eases: BTreeMap<u32, Ease> /*segment start frame*/, pub pins: Vec<Pin>, pub events: Vec<(String, u32)>, pub airborne: Vec<(u32, u32)>, pub weapon: Option<Weapon> }` — `len` = last frame index; frames are `0..=len`.
  - `Clip::sample(&self, rig: &Rig, frame: u32) -> Pose` — no keys → rest pose; otherwise find surrounding keys, slerp each bone (hemisphere-corrected) and lerp `hips_t` with the segment's ease; before first key / after last key hold that key; then for each pin covering `frame`, re-solve that effector with `Goal::At(eff, pinned_world)`.
  - `Clip::sample_all(&self, rig: &Rig) -> Vec<Pose>`
  - `pub struct Project { pub rig: Option<Rig>, pub clips: BTreeMap<String, Clip>, pub current: Option<String>, pub poses: BTreeMap<String, Pose> }` (Rig skipped by serde; stores `rig_path` + `map` instead.)
  - `Project::builtin_poses(rig: &Rig) -> BTreeMap<String, Pose>` — `idle`: hands at fwd 0, up 0.50h, left/right 0.12h, elbows aim back; `guard`: rhand at fwd 0.15h up 0.80h right 0.07h, lhand at fwd 0.20h up 0.82h left 0.06h, elbows aim down. h = rig height. Feet stay at rest.
  - `Project::save(&self, path: &Path) -> Result<()>` / `Project::load(path: &Path) -> Result<Project>`; sidecar path = `<glb stem>.grinder.json` beside the GLB. Write atomically (write tmp, rename).

- [ ] **Step 1: Failing tests**

```rust
#[test] fn sample_holds_before_first_and_after_last_key() {}
#[test] fn sample_midpoint_linear_is_halfway() { /* two keys f0,f10 rotating r_upperarm 0→90° yaw, Linear → f5 ≈ 45° ±0.5° */ }
#[test] fn ease_in_is_slower_at_start() { /* same keys, Ease::In → f2 angle < Linear f2 angle */ }
#[test] fn step_holds_until_next_key() { /* Ease::Step → f9 equals f0 */ }
#[test] fn pinned_foot_does_not_slide_between_keys() { /* keys move hips forward 0.3m, lfoot pin f0-10 → lfoot world drift < 1mm on all frames */ }
#[test] fn slerp_takes_short_path_on_sign_flip() { /* key2 rotation stored as -q → midpoint angle is small, not ~180° */ }
#[test] fn project_save_load_round_trip() { /* clips, events, pins, poses survive; file name ends .grinder.json */ }
#[test] fn builtin_idle_hands_below_hips_height_plus_margin() { /* idle rhand up-coord ≈ 0.50h ±2cm */ }
```

- [ ] **Step 2: Run** `cargo test --test clip` — FAIL. **Step 3: Implement.** **Step 4: Run** — 8 passed. **Step 5: Commit** `"clips, sampling, project file"`

---

### Task 7: Command language parser

**Files:**
- Create: `src/core/cmd.rs`
- Test: `tests/cmd.rs`

**Interfaces:**
- Produces:
  - `pub struct Pos { pub fwd: f32, pub up: f32, pub right: f32 }` (left/back/down negate).
  - `pub enum Cmd {`
    `NewClip { name: String, len: u32, fps: u32, from: Option<String> },` — `clip <name> len <n> [fps <n>] [from <pose>]`
    `KeyGoals { frame: u32, goals: Vec<GoalSpec> },` — `f<n>: <goal> ; <goal> ; ...`
    `CopyPose { frame: u32, src: PoseRef },` — `f<n> = <pose name | f<m>>`
    `Hold { from: u32, to: u32 },` — `f<a>-<b> hold`
    `Pin { eff: Effector, from: u32, to: u32 },` — `<eff> pin f<a>-<b>`
    `Ease { from: u32, to: u32, ease: Ease },` — `ease f<a>-<b> in|out|inout|linear|step`
    `Event { name: String, frame: u32 },` — `event <name> f<n>`
    `Airborne { from: u32, to: u32 },` `Del { frame: u32 },` `SavePose { name: String, frame: u32 },` `Weapon { hand: Side, length: f32 } }` — `weapon rhand 0.9`
  - `pub enum GoalSpec { At(Effector, Pos), Move(Effector, Pos), Aim(Std, Pos), Face(Side, Pos), WeaponAim(Pos), Rot(Std, Axis, f32) }`, `pub enum Axis { Yaw, Pitch, Roll }`. Goal syntax: `<eff> at <pos>`, `<eff> move <pos>`, `<lknee|rknee|lelbow|relbow> aim <pos>` (parsed to `Aim(LShin|RShin|LForeArm|RForeArm, …)`), `<lhand|rhand> face <pos>`, `weapon aim <pos>`, `<std bone name> yaw|pitch|roll <deg>`. `<pos>` = any of `fwd|back|up|down|left|right <num>` pairs in any order, or bare direction words with implied 1 (`aim fwd`).
  - `pub fn parse(text: &str) -> Result<Vec<Cmd>, String>` — splits lines; `;` separates goals inside a `f<n>:` line and also separates top-level commands on a line without `f<n>:`; blank lines and `#` comments ignored. Error format: `line <n>: unknown '<tok>' (did you mean '<closest>'?)` using Levenshtein distance ≤ 2 over the valid words for that position; otherwise `line <n>: unknown '<tok>'`.
  - `pub const CHEATSHEET: &str` — the language reference for the `pose` tool description, ≤ 1600 chars, ending with the attack recipe: `Attack: anticipation (wind-up, readable) → strike 2–4 frames @30fps → hold 2–4 frames on impact (event hit) → overshoot → recover to idle. Pin planted feet.`

- [ ] **Step 1: Failing tests**

```rust
#[test] fn parses_spec_example() { let c = parse(SPEC_EXAMPLE /* §7 block verbatim */).unwrap(); assert_eq!(c.len(), 11); }
#[test] fn key_line_goals() { let c = parse("f6: rhand at fwd 0.15 up 1.35 right 0.1 ; hips yaw -25 ; rknee aim fwd").unwrap(); /* 3 goals, values exact */ }
#[test] fn left_negates_right() { /* "lhand at left 0.2" → right == -0.2 */ }
#[test] fn typo_suggests() { assert_eq!(parse("f6: rhnd at fwd 1").unwrap_err(), "line 1: unknown 'rhnd' (did you mean 'rhand'?)"); }
#[test] fn bad_number() { assert!(parse("f6: rhand at fwd abc").unwrap_err().starts_with("line 1:")); }
#[test] fn comments_and_blank_lines_ignored() {}
#[test] fn cheatsheet_fits_budget() { assert!(CHEATSHEET.len() <= 1600); }
```

- [ ] **Step 2: Run** `cargo test --test cmd` — FAIL. **Step 3: Implement** (hand-written tokenizer; Levenshtein inline, no crate). **Step 4: Run** — 7 passed. **Step 5: Commit** `"command parser"`

---

### Task 8: Applying commands

**Files:**
- Create: `src/core/apply.rs`
- Test: `tests/apply.rs`

**Interfaces:**
- Consumes: `Cmd`, `Project`, `Clip`, `ik::solve`, `CharFrame`.
- Produces: `pub fn apply(project: &mut Project, cmds: Vec<Cmd>) -> Result<String, String>` — **all-or-nothing**: work on a clone, replace `*project` only on success. Success reply: `ok <n> keys` plus one line per IK warning (`rhand out of reach by 1.8m at f6`). Errors (no state change): `no rig loaded — call rig first`, `no clip — start with: clip <name> len <n>`, `f30 past clip end (len 24)`, `unknown pose '<x>'`.
- Rules: `KeyGoals` starts from the existing key at that frame if any, else the sampled pose at that frame; converts `GoalSpec` → `Goal` with `CharFrame` (positions relative to `origin`; `Move` relative to the effector's current world position); stores the goal text in `Key.goals` and sets `edited = false`. `NewClip` sets `current`; `from <pose>` places that pose at f0 and f`len`.

- [ ] **Step 1: Failing tests**

```rust
#[test] fn spec_example_applies() { assert!(apply(&mut p, parse(SPEC_EXAMPLE).unwrap()).unwrap().starts_with("ok")); }
#[test] fn error_leaves_project_unchanged() { let before = to_json(&p); assert!(apply(&mut p, parse("f6: rhand at fwd 0.5\nf99: rhand at fwd 0.5").unwrap()).is_err()); assert_eq!(to_json(&p), before); }
#[test] fn past_end_message() { assert_eq!(err, "f99 past clip end (len 24)"); }
#[test] fn no_rig_message() { assert_eq!(apply(&mut Project::default(), cmds).unwrap_err(), "no rig loaded — call rig first"); }
#[test] fn move_is_relative() { /* f6 rhand move up 0.1 → rhand up-coord rises 10cm ±0.5cm vs sampled f6 */ }
#[test] fn warnings_carry_frame() { /* unreachable target at f6 → reply line "rhand out of reach by ...m at f6" */ }
```

- [ ] **Step 2: Run** `cargo test --test apply` — FAIL. **Step 3: Implement.** **Step 4: Run** — 6 passed. **Step 5: Commit** `"apply commands"`

---

### Task 9: Numeric checks

**Files:**
- Create: `src/core/checks.rs`
- Test: `tests/checks.rs`

**Interfaces:**
- Consumes: `Clip::sample_all`, `Rig`, `CharFrame`, `Mapping`.
- Produces:
  - `pub fn run(rig: &Rig, clip: &Clip, range: Option<(u32, u32)>, only: Option<&[&str]>) -> String` — first line `ok <passed>/<run>`, then `timing` summary line, then one line per failure, then `skip <check>: no <bone>` lines.
  - Check names: `slide ground balance limits clip pop arc timing ends`.
- Definitions (thresholds are defaults; values from spec §9 where it pins them):
  - `slide`: a foot joint with up-coord within 2 cm of its rest height on consecutive frames, or pinned, moves horizontally > 1 cm → `slide lfoot f7-f10 max 3cm`.
  - `ground`: foot/toe/hand joint > 1 cm below its rest height (toes/feet) or below 0 (hands) → `ground rhand f12 -4cm`; both ankles > 5 cm above rest height outside `airborne` → `float f14-f16`.
  - `balance`: COM from Winter segment-mass fractions (head+neck 0.081, trunk 0.497 split hips→chest midpoint, upperarm 0.028, forearm 0.016, hand 0.006, thigh 0.100, shank 0.0465, foot 0.0145; segment COM at mid-bone) projected to the floor; support polygon = convex hull of foot and toe points of grounded feet, each widened by 0.04·h half-width; fails if > 3 cm outside for > 3 consecutive frames outside `airborne` → `balance f12-f15 com out 6cm fwd`.
  - `limits`: knee/elbow bend angle outside 0°–150° (negative = hyperextension, tolerance 5°) → `limits r_shin f9 -12°`.
  - `clip`: capsules (radius × h: trunk 0.09, head 0.06 sphere, upperarm 0.030, forearm 0.025, thigh 0.045, shin 0.035) between non-adjacent segments overlap > 1 cm → `clip r_forearm/chest f8-f9 3cm`.
  - `pop`: per-bone angular change in one frame > 30° and > 3× the mean of its neighbouring two frames' changes → `pop l_forearm f11 48°`.
  - `arc`: for the strike effector, while speed > 0.5 m/s, velocity direction turns > 90° between consecutive frames → `arc weapon_tip f8`.
  - `timing` (always printed): strike effector = `weapon_tip` if weapon set, else the hand/foot with highest peak speed; strike = contiguous frames around the peak with speed > 50% of peak; anticipation = frames from 0 to strike start; hold = frames after strike with speed < 10% of peak; recovery = rest. Line: `timing ant 6 strike 3 hold 3 rec 12 peak 9.1m/s f9`; warn `weak strike: strike >= anticipation` when strike frames ≥ anticipation frames.
  - `ends`: f0 and f`len` vs `idle`: any mapped bone > 10° or hips > 3 cm off → `ends f24 r_upperarm 22°`.

- [ ] **Step 1: Failing tests** — one good and one bad fixture clip per check, built with `apply` + `parse`:

```rust
#[test] fn clean_jab_passes_all() { assert!(run(&r, &jab, None, None).starts_with("ok 9/9")); }
#[test] fn sliding_foot_detected() { /* remove pins, move hips 0.3 fwd → line starts "slide lfoot" */ }
#[test] fn hand_below_floor_detected() {}
#[test] fn lean_out_of_balance_detected() { /* chest at fwd 0.6 up 1.0 for f5-f12 → "balance f" */ }
#[test] fn airborne_suppresses_float_and_balance() {}
#[test] fn hyperextended_knee_detected() { /* r_shin pitch +30 the wrong way */ }
#[test] fn hand_through_chest_detected() { /* rhand at fwd 0.0 up 1.25 right -0.05 → "clip r_hand" or "clip r_forearm" */ }
#[test] fn pop_detected() { /* single-frame 90° flip on l_forearm */ }
#[test] fn timing_line_always_present_and_weak_warned() {}
#[test] fn ends_off_idle_detected() {}
#[test] fn missing_toes_skips_cleanly() { assert!(out.contains("skip ") || out.starts_with("ok")); /* never panics */ }
```

- [ ] **Step 2: Run** `cargo test --test checks` — FAIL. **Step 3: Implement.** **Step 4: Run** — 11 passed. **Step 5: Commit** `"numeric checks"`

---

### Task 10: Inspect

**Files:** Create `src/core/inspect.rs`; Test `tests/inspect.rs`

**Interfaces:**
- Produces: `pub fn inspect(rig: &Rig, clip: &Clip, frames: &[u32], what: &[String]) -> Result<String, String>` — `what` holds effector names or `Std` names (empty = all 8 effectors). First line `cm fwd,up,right`; then one line per frame: `f9 rhand 0,145,75 lfoot 10,0,-9`. `com` is a valid `what` item. Unknown name → error with suggestion (reuse the Levenshtein helper from `cmd.rs`, make it `pub(crate)`).

- [ ] **Step 1: Failing tests**: `header_and_format` (exact string for a keyless clip on the fixture, `rhand` at f0: `f0 rhand 0,145,70`), `unknown_name_suggests`, `com_supported`.
- [ ] **Step 2: Run** `cargo test --test inspect` — FAIL. **Step 3: Implement.** **Step 4: Run** — 3 passed. **Step 5: Commit** `"inspect"`

---

### Task 11: Contact sheet

**Files:** Create `src/core/sheet.rs`; Test `tests/sheet.rs`

**Interfaces:**
- Produces: `pub enum View { Side, Front, Top }`; `pub fn contact_sheet(rig: &Rig, clip: &Clip, frames: &[u32], view: View) -> Result<(Vec<u8> /*png*/, String /*caption*/), String>`.
- Layout: cell 128×128 px, columns = min(n, 6), max 18 frames (error above), white background, floor line gray. Side view: fwd → +x screen, up → −y; Front: right → +x; Top: right → +x, fwd → −y. Scale so a standing figure of height h fills 85% of the cell height, same scale in every cell. Lines width 3 px: left limbs `#3b82f6`, right `#ef4444`, spine/neck/head `#6b7280`, weapon `#eab308`; COM dot `#16a34a` radius 3. No text in the image; caption = `cells L→R, top→bottom: f0 f3 f6 …`.

- [ ] **Step 1: Failing tests**: `png_dimensions` (7 frames → 768×256, decode with `tiny_skia::Pixmap::decode_png`), `too_many_frames_errors` (19 → Err), `caption_lists_frames`, `left_limb_is_blue_somewhere` (some pixel equals `#3b82f6` ±10 per channel).
- [ ] **Step 2: Run** `cargo test --test sheet` — FAIL. **Step 3: Implement** with `PathBuilder`, `Pixmap::stroke_path`, `fill_path`, `encode_png`. **Step 4: Run** — 4 passed. **Step 5: Commit** `"contact sheet"`

---

### Task 12: GLB export

**Files:** Modify `src/core/export.rs` (has `pack_glb` from Task 2); Test `tests/export.rs`

**Interfaces:**
- Consumes: `Rig { doc, bin, bone_node }`, `Clip::sample_all`, `CharFrame`, `pack_glb`.
- Produces: `pub struct ExportOpts { pub root_motion: bool, pub force: bool }`; `pub fn export(rig: &Rig, clips: &[&Clip], out: &Path, opts: ExportOpts) -> Result<String, String>` → `wrote <file> <n> clips <kb>KB`.
- Rules:
  - Refuse when `out` == `rig.source` (canonicalized): `won't overwrite the source model`; refuse when `out` exists and `!force`: `<file> exists (pass force)`; refuse when parent dir missing.
  - Start from a clone of `rig.doc` + `rig.bin`; drop existing animations with the same names as exported clips; append, per clip, one `Animation` named after the clip: input accessor = frame times `i / fps` (f32, min/max set — required by glTF), output per mapped bone = `VEC4` rotations (bone-local, hemisphere-continuous: if `dot(q_i, q_{i-1}) < 0` negate `q_i`), plus `VEC3` translation for the hips node. Sampler interpolation `LINEAR`.
  - In place (default): base(t) = horizontal (fwd/right) midpoint of the two foot joints projected to floor; subtract `base(t) − base(0)` from hips translation each frame (converted into the hips node's parent space, including `root_world` scale). Vertical untouched. `root_motion: true` skips this.
  - Events: `animation.extras = {"events":[{"name":"hit","time":0.3}]}`.
  - Append all new data to the single BIN buffer, 4-byte aligned; update `buffers[0].byteLength`.

- [ ] **Step 1: Failing tests**

```rust
#[test] fn exported_glb_reimports_with_clip() { /* export jab, gltf::Gltf::from_slice → one animation "jab", channels for 21 bones + hips translation, 25 keyframes */ }
#[test] fn refuses_to_overwrite_source() {}
#[test] fn refuses_existing_without_force() {}
#[test] fn in_place_removes_travel() { /* clip stepping forward 0.4m with feet → exported hips horizontal drift f0→fLen < 1cm; root_motion=true → ≈ 40cm */ }
#[test] fn vertical_motion_kept_in_place() { /* crouch clip → hips y drop preserved */ }
#[test] fn rotations_hemisphere_continuous() { /* all consecutive baked quats dot >= 0 */ }
#[test] fn events_in_extras() { /* animation.extras.events[0] == {"name":"hit","time":0.3} for event hit f9 @30fps */ }
#[test] fn original_mesh_untouched() { /* meshes/skins/node count of non-animation parts equal the source */ }
```

- [ ] **Step 2: Run** `cargo test --test export` — FAIL. **Step 3: Implement.** **Step 4: Run** — 8 passed.
- [ ] **Step 5: Add the three.js + validator CI check** — `tests/js/package.json` (dev deps: `three`, `gltf-validator`), `tests/js/load.mjs` (reads a GLB path from argv, parses it with `GLTFLoader.parse` on an `ArrayBuffer`, exits 1 if `animations.length === 0` or `animations[0].userData.events` is missing). A test `#[ignore] fn js_loader_accepts_export()` writes the export to a temp file and runs `node tests/js/load.mjs <file>` and `npx gltf-validator <file>` (expect 0 errors). Run locally: `cd tests/js && npm ci && cd ../.. && cargo test --test export -- --ignored` — Expected: pass.
- [ ] **Step 6: Commit** `"GLB export with in-place default and events"`

---

### Task 13: MCP server (7 tools)

**Files:** Create `src/mcp.rs`; Modify `src/main.rs`; Test `tests/mcp.rs`

**Interfaces:**
- Consumes: everything above.
- Produces: `pub struct Grinder { state: Arc<Mutex<Project>> }` with `#[tool_router(server_handler)]`. Each tool takes one `Parameters<Arg>` where `#[derive(Deserialize, JsonSchema)] struct Arg { cmd: String }` (for `pose`: field `lines`). Errors are returned as normal text results starting `error: ` (not protocol errors) so every client shows them to the model.

| Tool | Description (exact, keep short) | `cmd` grammar → core call |
|---|---|---|
| `rig` | `Load a rigged humanoid GLB. cmd: "load <path>" \| "builtin" \| "map <std>=<bone> ..." \| "info"` | `load_glb` (+ load sidecar if present) → `<n> bones, mapped <k>/21, height <cm>cm` + `describe_unmapped` lines; `builtin` → error `builtin model not bundled yet` until the CC0 asset is added (see Step 6) |
| `clip` | `Manage clips. cmd: "list" \| "use <name>" \| "delete <name>" \| "rename <a> <b>"` | → `punch_r 24f@30 keys:0,6,9,12,24` per clip |
| `pose` | `CHEATSHEET` | `parse` → `apply` |
| `check` | `Check current clip. cmd: "[fA-B] [names,comma,separated]" or ""` | `checks::run` |
| `inspect` | `Joint positions. cmd: "f9,f12 rhand,lfoot" (cm fwd,up,right)` | `inspect` |
| `contact_sheet` | `One PNG of stick figures. cmd: "f0,f3,f6" or "every 3" + " side\|front\|top"` | `contact_sheet` → image content (base64 PNG, `image/png`) + caption text |
| `export` | `Write GLB. cmd: "<path> [all\|clip,names] [root_motion] [force]"` | `export` |

- After every successful mutating call (`rig load/map`, `clip use/delete/rename`, `pose`), save the sidecar.
- `main.rs`: tokio main; `Grinder::new().serve(rmcp::transport::stdio()).await?.waiting().await?` (confirm exact call names against rmcp 3 docs on docs.rs; `stdio_pipes()` is the Linux-optimized alternative).

- [ ] **Step 1: Failing tests** (call the handler methods directly, no transport)

```rust
#[tokio::test] async fn full_session_jab() { /* rig load fixture → pose (golden jab text) → check → export; every reply has no "error:" ; check reply starts "ok 9/9" */ }
#[tokio::test] async fn errors_are_text_results() { /* pose before rig → reply == "error: no rig loaded — call rig first" */ }
#[tokio::test] async fn schemas_within_budget() { let json = serde_json::to_string(&Grinder::tool_router().list_all()).unwrap(); assert!(json.len() / 4 < 1500, "{}", json.len()); }
#[tokio::test] async fn session_io_within_budget() { /* sum of request + reply chars for full_session_jab (excluding image bytes) / 4 < 10_000 */ }
#[tokio::test] async fn sidecar_written_after_pose() {}
```

- [ ] **Step 2: Run** `cargo test --test mcp` — FAIL. **Step 3: Implement.** **Step 4: Run** — 5 passed.
- [ ] **Step 5: Manual smoke test with a real client.** `cargo build --release`; add to opencode (`opencode.json` → `"mcp": {"grinder": {"type": "local", "command": ["<abs path>/target/release/grinder"]}}`) and Claude Code (`claude mcp add grinder <abs path>/target/release/grinder`); ask each to "load <fixture glb> and make a right jab, check it, export it". Expected: tools listed, check prints `ok`, GLB written. Note any client that rejects the schema.
- [ ] **Step 6: Built-in model (needs the user).** Ask the user to download Mesh2Motion's human rig (not a Quaternius character — that rig is the blind test) and confirm its license file says CC0; then add it under `assets/` with the license text, embed with `include_bytes!`, and make `rig builtin` load it. If the license is not CC0, skip and leave the error message.
- [ ] **Step 7: Commit** `"MCP server with 7 tools"`

---

### Task 14: Golden clips, CI, README

**Files:** Create `tests/golden/jab.txt`, `tests/golden/overhead.txt`, `tests/golden/kick.txt`, `tests/golden.rs`, `.github/workflows/ci.yml`; Modify `README.md`

**Interfaces:** Consumes `parse`, `apply`, `checks::run`, `export`.

- [ ] **Step 1: Write the three command scripts** on the fixture rig (1.80 m): `jab` (24 f, right hand, feet pinned, event hit at strike end), `overhead` (36 f, `weapon rhand 0.9`, two-hand style: lhand follows near rhand, wind-up above head, strike down to fwd 0.6 up 0.5, event hit), `kick` (30 f, right front kick, left foot pinned, rfoot to fwd 0.6 up 0.9 at strike, balance kept by chest lean back). Use the §7 grammar only.
- [ ] **Step 2: Failing test** `golden_clips_pass_all_checks`: each script → `apply` → `checks::run` starts with `ok 9/9` and has no `weak strike`; `golden_clips_export` → `export` to temp dir succeeds.
- [ ] **Step 3: Run** `cargo test --test golden` — tune the scripts (not the thresholds) until it passes. Expected: 2 passed.
- [ ] **Step 4: CI** — GitHub Actions on push/PR, `ubuntu-latest` + `windows-latest` + `macos-latest`: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`; on ubuntu also `cd tests/js && npm ci` then `cargo test -- --ignored`.
- [ ] **Step 5: README** — what it is (2 lines), what's different from blender-mcp / kimodo-mcp / mixamo-mcp (the spec §3 table, short), install (`cargo install --git …` until releases exist), copy-paste config for Claude Code, opencode, Codex CLI, Cursor, Gemini CLI, the 7 tools in one table, license line. Leave a placeholder for the demo GIF.
- [ ] **Step 6: Blind rig test (the user, in a separate session).** The user loads their own Quaternius Universal Base Characters rig through a real MCP client, with no help from the builder, and asks for a jab. Record what failed (unmapped joints, wrong side, bad height, failed checks) as GitHub issues. Fix each in the general path (position fallback, frame detection, checks) with a regression test on a fixture shaped like the failure. **Never add a rule that names this pack's bones.**
- [ ] **Step 7: Engine import check (manual, spec §11).** Import a `jab.glb` exported in the blind test into Godot 4 and Blender. Record in README under "Engine notes": clip plays correctly (yes/no), whether `events` extras survive (Godot: node/animation metadata; Blender: custom properties), and any import setting needed.
- [ ] **Step 8: Run full suite** `cargo test && cargo clippy -- -D warnings` — Expected: all pass, no warnings.
- [ ] **Step 9: Commit** `"golden clips, CI, README"`

---

## Plan 2 (written after this one ships)

Viewer (embedded three.js page, axum `ws`, 127.0.0.1 + token + Origin check), drag posing via IK over WebSocket, auto-balance (hips shift), shared undo log, rotate gizmo, timeline retime, onion skin, motion trail, Show travel toggle, feedback basket, and the `viewer` + `feedback` tools.
