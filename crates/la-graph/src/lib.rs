//! The architecture graph: what exists in a project, how it is connected, and the evidence.
//!
//! Every relationship says how it is known ([`Certainty`]) and where ([`Evidence`]), so a
//! reader can always tell what the code states from what a rule of thumb suggests.

mod model;
mod trace;
mod view;

pub use model::*;
pub use trace::{TraceStep, MAX_TRACE_STEPS};
pub use view::{View, ViewEdge, ViewNode, ViewOptions};
