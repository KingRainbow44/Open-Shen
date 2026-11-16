//! The message broker's backend-independent half: identities, subjects, envelope, typed routes.

mod identity;
mod subject;

pub use identity::{Identity, IdentityError, Incarnation, Region, Scope, ServerId, ServiceKind};
pub use subject::{Delivery, QueueGroup, Subject, SubjectError, SubjectParts};
