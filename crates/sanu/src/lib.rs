//! Compares two versions of a source file by its syntax.

/// The functions and scopes a file declares, the same for every language.
pub mod declarations;
/// The whole of it: two texts in, rows out.
pub mod diff;
/// What each language needs from us: read, format and compare.
pub mod language;
/// Lays out a text at a width and says which original lines each line came from.
pub mod layout;
/// Which parts of two texts changed, carried from one layout to another.
pub mod marks;
/// Says which tokens of two texts are the same.
pub mod matcher;
/// Finds code that moved to another place in the file.
pub mod moves;
/// Gives the old side the line breaks of the new one.
pub mod relayout;
/// Puts the lines of both sides next to each other.
pub mod rows;
/// A text as tokens and blocks, the same for every language.
pub mod source;
/// Pairs up two layouts of the same code.
pub mod walk;

mod blocks;
mod depth;
mod jsx;
mod loose;
mod nesting;
mod words;

/// Which tokens match between the two versions, worked out by our changed copy of difftastic.
pub use difftastic_matching as matching;
