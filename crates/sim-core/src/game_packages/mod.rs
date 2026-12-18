//! Decide which game backend owns a package before opening a session.
mod package_kind;
mod strict_package_kind;

pub use package_kind::{PackageSetKind, has_authored_manifest, package_set_kind};
pub use strict_package_kind::package_set_kind_strict;
