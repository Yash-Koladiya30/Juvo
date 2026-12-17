//! Windows implementations of the platform traits.
//!
//! The external `windows` crate is always referred to as `::windows` here to
//! avoid confusion with this module's name.

mod capture;

pub use capture::WinScreenSource;
