use crate::core::automap::Mapping;
use crate::core::clip::Clip;
use crate::core::ik::{self, Effector, Goal};
use crate::core::rig::Rig;
use crate::core::skeleton::{Pose, Std};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Default, Serialize, Deserialize)]
pub struct Project {
    #[serde(skip)]
    pub rig: Option<Rig>,
    pub rig_path: Option<PathBuf>,
    pub map: Option<Mapping>,
    pub clips: BTreeMap<String, Clip>,
    pub current: Option<String>,
    pub poses: BTreeMap<String, Pose>,
}

impl Clone for Project {
    /// The rig is shared read-only data; clones (for all-or-nothing edits) don't own it.
    fn clone(&self) -> Self {
        Project {
            rig: None,
            rig_path: self.rig_path.clone(),
            map: self.map.clone(),
            clips: self.clips.clone(),
            current: self.current.clone(),
            poses: self.poses.clone(),
        }
    }
}

/// Project files live in the user's data folder, not next to the model (where a game would ship them).
pub fn sidecar_path(glb: &Path) -> PathBuf {
    let canon = glb.canonicalize().unwrap_or_else(|_| glb.to_path_buf());
    let h = canon
        .to_string_lossy()
        .bytes()
        .fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ b as u64).wrapping_mul(0x100000001b3)
        });
    let stem = glb
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    data_dir().join(format!("{stem}-{h:016x}.json"))
}

pub fn data_dir() -> PathBuf {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    env("GRINDER_DATA_DIR").unwrap_or_else(|| {
        if cfg!(windows) {
            env("APPDATA").unwrap_or_default().join("grinder")
        } else if cfg!(target_os = "macos") {
            env("HOME")
                .unwrap_or_default()
                .join("Library/Application Support/grinder")
        } else {
            env("XDG_DATA_HOME")
                .unwrap_or_else(|| env("HOME").unwrap_or_default().join(".local/share"))
                .join("grinder")
        }
    })
}

impl Project {
    pub fn clip(&self) -> Option<&Clip> {
        self.current.as_ref().and_then(|c| self.clips.get(c))
    }

    /// Built-in poses scaled to the rig: `idle` (arms down) and `guard` (fists up).
    pub fn builtin_poses(rig: &Rig) -> BTreeMap<String, Pose> {
        let (h, f) = (rig.height, &rig.frame);
        let mk = |goals: &[Goal]| ik::solve(rig, &rig.rest_pose(), goals, None).0;
        // arms hang relaxed: hands a little in front of the shoulders, elbows out and slightly back
        let rest = rig.rest_world();
        let sh = |s: Std| {
            rig.map
                .get(s)
                .map_or(0.0, |b| f.from_world(rest[b].translation.into()).0)
        };
        let idle = mk(&[
            Goal::At(
                Effector::LHand,
                f.to_world(sh(Std::LUpperArm) + 0.04 * h, 0.49 * h, -0.165 * h),
            ),
            Goal::At(
                Effector::RHand,
                f.to_world(sh(Std::RUpperArm) + 0.04 * h, 0.49 * h, 0.165 * h),
            ),
            Goal::Pole(Std::LForeArm, -f.right - f.fwd * 0.5),
            Goal::Pole(Std::RForeArm, f.right - f.fwd * 0.5),
        ]);
        let guard = mk(&[
            Goal::At(Effector::RHand, f.to_world(0.15 * h, 0.80 * h, 0.07 * h)),
            Goal::At(Effector::LHand, f.to_world(0.20 * h, 0.82 * h, -0.06 * h)),
            Goal::Pole(Std::LForeArm, -f.up),
            Goal::Pole(Std::RForeArm, -f.up),
        ]);
        BTreeMap::from([("idle".to_string(), idle), ("guard".to_string(), guard)])
    }

    /// Named pose: user-saved first, then built-in.
    pub fn pose(&self, name: &str) -> Option<Pose> {
        self.poses.get(name).cloned().or_else(|| {
            self.rig
                .as_ref()
                .and_then(|r| Self::builtin_poses(r).remove(name))
        })
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn load(path: &Path) -> anyhow::Result<Project> {
        Ok(serde_json::from_slice(&std::fs::read(path)?)?)
    }
}
