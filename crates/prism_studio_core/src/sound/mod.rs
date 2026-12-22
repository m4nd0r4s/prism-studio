//! The sound editor's data side (S9): the sound files of a project by section, who uses what, and what a sound file measures and looks like.
//!
//! The sound data are Studio data assets (`*.sound.data.ron`, `.mix`, `.space`, `.surface`, `.footwear`, `.impact`, `.class`, `.ambience`, `.music`,
//! `.score`), edited with the typed Data view like any other; what is added here is the library by section, the voices matrix, the used-by
//! index, and the analysis (waveform, spectrogram, LUFS). The audition and the mix console live in the Studio, over the game's own engine.

pub mod analysis;
pub mod library;

pub use library::{Entry, Kind, Library, Section, UsedBy, UsedKind, Voice};
