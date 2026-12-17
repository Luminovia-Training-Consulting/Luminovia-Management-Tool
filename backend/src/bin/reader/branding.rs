//! Public reads expose only published, installation-specific settings.
//! The PWA probe never grants access to the icon or scanner bytes.
use super::{Projection, commands::Commands};

#[path = "branding/built.rs"]
mod built;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("branding_installation", built::installation()),
    built_view!("branding_name", built::name()),
    built_view!("branding_links", built::links()),
    built_view!("branding_logo", built::logo()),
    built_view!("branding_icon", built::icon()),
    built_view!("branding_admin", built::admin()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    built::commands(c)
}
