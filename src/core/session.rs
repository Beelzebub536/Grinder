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

    /// A new model: fresh history.
    pub fn reset(&mut self, p: Project) {
        *self = Session {
            ai: p.clips.clone(),
            p,
            ..Session::default()
        };
    }
}
