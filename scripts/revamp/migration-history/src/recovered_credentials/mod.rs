//! Isolated restore checks. A bounded metadata line precedes the read-only
//! psql stream. Passwords never enter generated statements or diagnostics.
mod dao;
mod environment;
mod proof;

use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{self, Read},
    path::PathBuf,
};
use zeroize::Zeroizing;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    temporary: PathBuf,
    notification: bool,
    ledger: Option<PathBuf>,
}

#[derive(Deserialize)]
struct Ledger {
    backend: Backend,
    accounts: FictionalAccounts,
}
#[derive(Deserialize)]
struct Backend {
    #[serde(rename = "serviceRoleFingerprint")]
    fingerprint: String,
}
#[derive(Deserialize)]
struct FictionalAccounts {
    admin: Account,
    lecturer: Account,
    peer: Account,
}
#[derive(Deserialize)]
struct Account {
    complete: bool,
    id: String,
    email: String,
    password: Zeroizing<String>,
}
struct Context {
    db: Zeroizing<String>,
    notification: bool,
    accounts: Vec<Account>,
}

fn accounts(raw: &str, service: &str) -> Option<Vec<Account>> {
    let ledger: Ledger = serde_json::from_str(raw).ok()?;
    let fingerprint = format!("{:x}", Sha256::digest(service.as_bytes()));
    if ledger.backend.fingerprint != fingerprint {
        return None;
    }
    let mut result = Vec::with_capacity(3);
    let FictionalAccounts {
        admin,
        lecturer,
        peer,
    } = ledger.accounts;
    for row in [admin, lecturer, peer] {
        let Account {
            id,
            email,
            password,
            ..
        } = &row;
        if !row.complete
            || id.len() != 36
            || !id.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit() && !b.is_ascii_uppercase()
                }
            })
            || email.is_empty()
            || email.len() > 320
            || email.chars().any(char::is_control)
            || password.is_empty()
            || password.len() > 72
            || password.contains('\0')
            || result.iter().any(|a: &Account| &a.id == id)
        {
            return None;
        }
        result.push(row);
    }
    Some(result)
}

impl Context {
    fn load(request: Request) -> Option<Self> {
        let (db, key) = environment::load(&request.temporary, request.notification).ok()?;
        let accounts = match request.ledger {
            None => Vec::new(),
            Some(path) => accounts(&environment::read_private(&path).ok()?, &key)?,
        };
        Some(Self {
            db,
            notification: request.notification,
            accounts,
        })
    }
    fn query(&self) -> String {
        let users = self
            .accounts
            .iter()
            .map(|a| (a.id.clone(), a.email.clone()))
            .collect::<Vec<_>>();
        dao::query(&users)
    }
    fn verify(&self, rows: &str) -> Option<Value> {
        let mut entries = BTreeMap::new();
        for row in rows.lines() {
            let (id, hash) = row.split_once('|')?;
            if hash.is_empty() || hash.len() > 1024 || entries.insert(id, hash).is_some() {
                return None;
            }
        }
        if entries.len() != dao::ROLES.len() + self.accounts.len() {
            return None;
        }
        for role in dao::ROLES {
            if !proof::verifies_scram(&self.db, entries.remove(role)?) {
                return None;
            }
        }
        for user in &self.accounts {
            let hash = entries.remove(user.id.as_str())?;
            if !hash.is_ascii()
                || hash.len() != 60
                || !matches!(&hash[..4], "$2a$" | "$2b$" | "$2y$")
                || !(4..=14).contains(&hash[4..6].parse::<u32>().ok()?)
                || !bcrypt::verify(user.password.as_bytes(), hash).ok()?
            {
                return None;
            }
        }
        Some(json!({
            "applicable":true,
            "recoveredEnvironmentAuthenticatesFiveRuntimeDatabaseRoles":true,
            "notificationWorkerEnvironmentRestored":self.notification,
            "savedFictionalAuthPasswordsVerified":self.accounts.len(),
        }))
    }
}

fn rejected() -> io::Error {
    io::Error::other("restored credential verification failed")
}
pub(super) fn run(plan: bool) -> io::Result<()> {
    let mut input = Zeroizing::new(String::new());
    io::stdin()
        .lock()
        .take(32769)
        .read_to_string(&mut input)
        .map_err(|_| rejected())?;
    if input.len() > 32768 {
        return Err(rejected());
    }
    let (meta, rows) = input.split_once('\n').ok_or_else(rejected)?;
    let request = serde_json::from_str(meta).map_err(|_| rejected())?;
    let context = Context::load(request).ok_or_else(rejected)?;
    if plan {
        if !rows.is_empty() {
            return Err(rejected());
        }
        println!("{}", context.query());
    } else {
        println!("{}", context.verify(rows).ok_or_else(rejected)?);
    }
    Ok(())
}

pub(super) fn fixture(plan: bool) -> io::Result<()> {
    if plan {
        println!("{}", dao::fixture());
        return Ok(());
    }
    let mut encoded = Zeroizing::new(String::new());
    io::stdin()
        .lock()
        .take(1025)
        .read_to_string(&mut encoded)
        .map_err(|_| rejected())?;
    if encoded.len() > 1024
        || !proof::verifies_scram("Fictional-only-never-a-user-password!", encoded.trim())
        || proof::verifies_scram("Wrong-fictional-password!", encoded.trim())
    {
        return Err(rejected());
    }
    println!("verified");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verifies_unique_runtime_roles_and_three_distinct_auth_accounts() {
        let mut ledger = json!({"backend":{"serviceRoleFingerprint":format!("{:x}",Sha256::digest(b"fictional-key"))},"accounts":{}});
        let mut rows = dao::ROLES
            .iter()
            .map(|role| format!("{role}|{}\n", proof::tests::FIXTURE))
            .collect::<String>();
        for (i, name) in ["admin", "lecturer", "peer"].iter().enumerate() {
            let id = format!("00000000-0000-4000-8000-{i:012}");
            ledger["accounts"][name] = json!({"complete":true,"id":id,"email":format!("{name}@example.invalid"),"password":"synthetic-ledger-only"});
            let hash = bcrypt::hash("synthetic-ledger-only", 4).unwrap();
            rows.push_str(&format!("{id}|{hash}\n"));
        }
        let raw = ledger.to_string();
        assert!(accounts(&raw, "wrong").is_none());
        let context = Context {
            db: Zeroizing::new("synthetic-only".into()),
            notification: true,
            accounts: accounts(&raw, "fictional-key").unwrap(),
        };
        assert!(!context.query().contains("synthetic"));
        let receipt = context.verify(&rows).unwrap();
        assert_eq!(receipt["savedFictionalAuthPasswordsVerified"], 3);
        assert!(!receipt.to_string().contains("synthetic"));
        assert!(
            context
                .verify(&rows.replace("postgres|", "authenticator|"))
                .is_none()
        );
        assert!(
            context
                .verify(&rows.replace("$2b$04$", "$2b$31$"))
                .is_none()
        );
        ledger["accounts"]["peer"]["id"] = ledger["accounts"]["admin"]["id"].clone();
        assert!(accounts(&ledger.to_string(), "fictional-key").is_none());
    }
}
