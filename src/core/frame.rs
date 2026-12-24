use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct CharFrame { pub fwd: Vec3, pub up: Vec3, pub right: Vec3, pub origin: Vec3 }

pub fn detect(_rest: &[glam::Affine3A], _map: &crate::core::automap::Mapping) -> CharFrame { CharFrame::default() }
