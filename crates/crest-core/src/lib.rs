//! Core data model of Crest Studios.
//!
//! Everything in here is platform independent and has no GPU or OS
//! dependencies, so it can be tested anywhere. The renderer, capture and
//! output crates read this model; the UI edits it through the methods on
//! [`SceneCollection`].

pub mod error;
pub mod layout;
pub mod persist;
pub mod profile;
pub mod scene;
pub mod services;
pub mod source;
pub mod transform;

pub use error::{CoreError, Result};
pub use scene::{Item, ItemId, ItemKind, Scene, SceneCollection, SceneId};
pub use source::{Source, SourceId, SourceKind};
pub use transform::{Crop, Transform};
