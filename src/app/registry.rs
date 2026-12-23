//! The list of all features (the menu).

use crate::core::settings::Shared;
use crate::core::update;
use crate::feature::Feature;
use crate::features::{disk::Disk, network::Network, settings::Settings};

/// Sidebar order. The last entry is pinned to the bottom.
pub fn features(settings: &Shared, updater: &update::Shared) -> Vec<Box<dyn Feature>> {
    vec![
        Box::new(Disk::new(settings.clone())),
        Box::new(Network::default()),
        Box::new(Settings::new(settings.clone(), updater.clone())),
    ]
}
