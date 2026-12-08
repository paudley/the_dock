//! Runs the Dock's existing Celsius assessment on a resolved requirement.

use super::Requirement;
use crate::guest::Guests;
use crate::store::World;
use anyhow::{Result, bail, ensure};
use serde::Serialize;
use std::path::Path;

/// The crate guest's verdict on one container's temperature guarantee.
#[derive(Serialize)]
pub struct Assessment {
    pub container: String,
    pub offered_low_c: i64,
    pub offered_high_c: i64,
    /// The registered crate whose `assess-load` guest ran.
    pub guest: String,
    pub verdict: &'static str,
}

/// Assess `requirement` against the guarantee of `container` in the run at `dir`.
///
/// This is the `assess-load` operation the simulation uses, with the resolved bounds as the
/// crate's requirement. The guest comes from the first registered crate that has the
/// operation, because the requirement's own crate has no package until it is registered.
///
/// # Errors
/// The container is unknown or has no guarantee, no registered crate has the operation,
/// or the guest refuses the call.
pub fn against_container(
    dir: &Path,
    container: &str,
    requirement: &Requirement,
) -> Result<Assessment> {
    let _guard = crate::store::lock(dir)?;
    let mut world = World::open(dir)?;
    let offered = world.load(container)?.asset().clone();
    ensure!(
        offered.role == "container",
        "{container} is not a container"
    );
    let (low, high) = (offered.number("low_c")?, offered.number("high_c")?);
    let guest = crate_guest(&mut world)?;
    let result = Guests::new()?.call(
        world.load(&guest)?,
        "assess-load",
        [requirement.lower_bound, requirement.upper_bound, low, high],
    )?;
    Ok(Assessment {
        container: container.to_owned(),
        offered_low_c: low,
        offered_high_c: high,
        guest,
        verdict: if result == 0 {
            "admissible"
        } else {
            "temperature-guarantee-mismatch"
        },
    })
}

/// The first registered crate whose release has the `assess-load` operation.
///
/// A requirement's own crate has no package until it is registered, so its assessment
/// runs on the guest of an existing crate.
///
/// # Errors
/// No registered crate has the operation.
pub fn crate_guest(world: &mut World) -> Result<String> {
    let ids: Vec<String> = world.index.assets.keys().cloned().collect();
    for id in ids {
        let holon = world.load(&id)?;
        if holon.asset().role == "crate"
            && holon
                .release
                .operations
                .iter()
                .any(|op| op == "assess-load")
        {
            return Ok(id);
        }
    }
    bail!("no registered crate has the assess-load operation")
}
