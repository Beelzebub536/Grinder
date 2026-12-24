use serde::{Deserialize, Serialize};

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Mapping { pub by_std: [Option<usize>; 21] }

pub fn automap(_sk: &crate::core::skeleton::Skeleton, _doc: &serde_json::Value) -> Mapping { Mapping::default() }
