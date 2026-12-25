use crate::core::clip::Clip;
use crate::core::project::Project;
use std::collections::BTreeMap;

const HISTORY: usize = 100;

/// Everything the AI and the viewer share: the project, undo/redo, the AI's last version
/// of each clip (for feedback diffs) and the feedback inbox.
#[derive(Default)]
pub struct Session {
    pub p: Project,
    pub ai: BTreeMap<String, Clip>,
    pub inbox: Vec<String>,
    undo: Vec<Project>,
    redo: Vec<Project>,
}

impl Session {
    /// Record `before` as one undo step.
    pub fn commit(&mut self, before: Project) {
        self.undo.push(before);
        if self.undo.len() > HISTORY {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn swap(&mut self, to_undo: bool) -> bool {
        let (from, to) = if to_undo {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        let Some(mut next) = from.pop() else {
            return false;
        };
        next.rig = self.p.rig.take();
        // the joint mapping lives in the project too: put it back on the rig
        if let (Some(r), Some(m)) = (next.rig.as_mut(), next.map.clone()) {
            r.map = m;
            r.frame = crate::core::frame::detect(&r.rest_world(), &r.map);
        }
        to.push(std::mem::replace(&mut self.p, next));
        true
    }

    pub fn undo(&mut self) -> bool {
        self.swap(true)
    }
    pub fn redo(&mut self) -> bool {
        self.swap(false)
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// After an AI step: the AI's version becomes what it just wrote. Keys the AI didn't touch
    /// keep the AI's earlier version, so the user's unsent viewer edits still show up as changes.
    pub fn merge_ai(&mut self, before: &Project) {
        let js = |k: &crate::core::clip::Key| serde_json::to_string(k).unwrap_or_default();
        let mut ai = BTreeMap::new();
        for (name, after) in &self.p.clips {
            let mut c = after.clone();
            if let (Some(prev), Some(old)) = (before.clips.get(name), self.ai.get(name)) {
                c.keys = after
                    .keys
                    .iter()
                    .filter_map(|(f, k)| {
                        if prev.keys.get(f).map(js) == Some(js(k)) {
                            old.keys.get(f).map(|o| (*f, o.clone()))
                        } else {
                            Some((*f, k.clone()))
                        }
                    })
                    .collect();
            }
            ai.insert(name.clone(), c);
        }
        self.ai = ai;
    }

    /// A new model: fresh history.
    pub fn reset(&mut self, p: Project) {
        *self = Session {
            ai: p.clips.clone(),
            p,
            // notes the user sent stay until the AI reads them
            inbox: std::mem::take(&mut self.inbox),
            ..Session::default()
        };
    }
}
