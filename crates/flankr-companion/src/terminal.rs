//! The terminal mode's client half: moved to libflankr's `terminal`
//! (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md, step 2). The
//! items public here before the move, and only those.

pub use libflankr::terminal::{TerminalStatus, Terminals, key_batches};
