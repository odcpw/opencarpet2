//! Decide which game backend owns a package before opening a session.
mod package_kind;
#[cfg(feature = "mc2")]
mod strict_package_kind;

pub use package_kind::{PackageSetKind, has_authored_manifest, package_set_kind};
#[cfg(feature = "mc2")]
pub use strict_package_kind::package_set_kind_strict;
