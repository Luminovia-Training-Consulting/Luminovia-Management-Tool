//! Installer-only wire text for the v1 activity triggers. Historical probes
//! reproduce complete trigger definitions, including whitespace. These are
//! never submitted as commands by the application or its workers.
#[path = "activity_wire_dao.rs"]
mod dao;
pub(crate) use dao::*;
