//! Topic selection, taxonomy and template ownership. Every command uses its
//! existing permission view. A failed check aborts the caller's transaction.
mod dao;
use super::ReadError;
pub use dao::{ImportTopics, taxonomy_lock_signatures};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::collections::{BTreeMap, BTreeSet};

pub mod prior {
    //! SHA-256 of retired topic writes as shipped in ff39f5a. The installer
    //! uses these only to recognize earlier writers during rolling updates.
    pub const EDIT_TEMPLATE: &str =
        "69d6b711222b173a8919b4e72e54504463ff5dae90b849ccf6e9ef1ca2fc2a87";
    pub const IMPORT_TEMPLATE: &str =
        "bb74abe52fab9956ddc516a94adc58427c27722a65191f67078a0b2c25273b26";
    pub const IMPORT_JOB: &str = "1f0b8b23ad5c21a6b8fe3e271316e9b1b47a25ef1b49cc391c556456e34c557c";
    pub const CREATE_TEMPLATE: &str =
        "5d19431e5e4ddee47d16a99e92a4cd8c8b0e7d975da33bf29d2d609fe9c80dc8";
    pub const CREATE_JOB: &str = "b3a15d657d53ac0ced83c071b15cf42aef2bfeabfaa452f88bbe6899fbd27710";
    pub const EDIT_JOB: &str = "659bfe5f7006e3985ae88b8078bea9ae37e07445622f3f97027aee016fcd313b";
    pub const COPY_JOB: &str = "f5c7898b381d38b68c2c2db1861786160d249615f3ae1cc7bbb4d4d79a0dce34";
    pub const REPLACEMENT: &str =
        "eabafb40e9af72ca81448bf70d72d639e5510caec2a7d41d1eefe6b846b78cbb";
    pub const SERIES_COPY: &str =
        "e97ca003b38b62d5b5e7bdf805ae701654d00f60d279c471a53ba90d723103e6";
    pub const PLAN_JOB: &str = "d05aaca69aefb13dd4ae562ab1928ba19563abc3b41f7e8d8c12f08d6ebcd302";
    pub const CREATOR_COPY: &str =
        "985d08ea45c8603bdf8ab3cdfe772cf24c705945f0a0d4c86d97987c4d244ff8";
    pub const ARCHIVE: &str = "27e5aafda0fde161ef91743cf208a8efbb70e5b862089c0a097beef31d3baae9";
    pub const OWN_EXPERTISE: &str =
        "5b876f638acf043a2a03f6a750d35419f35707eb30c4201ef4b16787cd16c0bd";
    pub const LECTURER: &str = "4a7150b3ce9089a289344a9b34736200b6f90996015fc90f7f242fe11d58a123";
}
type Result<T> = std::result::Result<T, ReadError>;

pub(super) async fn arm(db: &mut PgConnection, statement: &'static str) -> Result<&'static str> {
    local_context!(db,"taxonomy_statement" => luminovia_domain::hex::encode_lower(&Sha256::digest(statement.as_bytes()))).await?;
    Ok(statement)
}

// Validate only new references. Unchanged links can retain an archived topic.
// Lock in UUID order against archival, including for a copy from another row.
pub(super) async fn topics(
    db: &mut PgConnection,
    values: &[impl AsRef<str>],
    statement: &'static str,
) -> Result<&'static str> {
    if values.len() > 50000 {
        return Err(ReadError::TooLarge);
    }
    let ids: BTreeSet<&str> = values.iter().map(AsRef::as_ref).collect();
    let ids: Vec<_> = ids.into_iter().collect();
    let active = dao::active(db, &ids).await?;
    if active.len() != ids.len() || active.contains(&false) {
        return Err(ReadError::BadRequest);
    }
    local_context!(&mut *db, "selected_topics" => ids.join(",")).await?;
    arm(db, statement).await
}

// Read back only rows written by this transaction, including savepoints.
// FOR SHARE prevents the checked template's ownership changing before commit.
pub(super) async fn owners(db: &mut PgConnection, runs: &[&str]) -> Result<()> {
    if !runs.is_empty() {
        let rows = dao::ownership(db, runs).await?;
        if rows.len() != runs.len() {
            return Err(ReadError::Conflict);
        }
        if rows
            .into_iter()
            .any(|(company, owner)| owner.is_some() && owner != company)
        {
            return Err(ReadError::BadRequest);
        }
    }
    local_context!(db, "taxonomy_statement" => "").await?;
    Ok(())
}

pub(super) async fn publication(db: &mut PgConnection, run: &str, opening: bool) -> Result<()> {
    if opening {
        owners(db, &[run]).await
    } else {
        owners(db, &[]).await
    }
}

pub(super) fn hierarchy<'a>(
    tree: &BTreeMap<&'a str, (Option<&'a str>, bool)>,
    key: Option<&str>,
    parent: Option<&str>,
    archive: bool,
) -> Result<()> {
    if archive && key.is_some() && tree.values().any(|&(p, active)| active && p == key) {
        return Err(ReadError::BadRequest);
    }
    let mut chain = BTreeSet::new();
    let mut next = parent;
    while let Some(id) = next {
        if Some(id) == key || !chain.insert(id) {
            return Err(ReadError::BadRequest);
        }
        let &(ancestor, active) = tree.get(id).ok_or(ReadError::BadRequest)?;
        if !archive && Some(id) == parent && !active {
            return Err(ReadError::BadRequest);
        }
        next = ancestor;
    }
    Ok(())
}
