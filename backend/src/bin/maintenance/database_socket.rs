//! Operator-installed Linux socket guard. Only explicit preparation creates
//! new directories. It never opens the parent gate or changes database state.
mod gate {
    use rustix::{
        fd::OwnedFd,
        fs::{
            self, AtFlags, Dir, FileType, Mode, OFlags, fchmod, fchown, fgetxattr_query, fstat,
            mkdirat, open, openat, statat,
        },
        io::Errno,
        process::{Gid, Uid},
    };
    use std::{collections::BTreeSet, fs::File, io, os::fd::AsFd};

    const GATE: &str = "luminovia-postgres";
    const SOCKETS: &str = "socket";
    const SOCKET: &str = ".s.PGSQL.5432";
    const LOCK: &str = ".s.PGSQL.5432.lock";

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub(super) enum Phase {
        Prepare,
        Verify,
        Check,
    }

    fn invalid() -> io::Error {
        io::ErrorKind::InvalidInput.into()
    }

    fn file(fd: OwnedFd) -> File {
        File::from(fd)
    }

    fn open_dir_at<F: AsFd>(parent: F, name: &str) -> io::Result<File> {
        Ok(file(openat(
            parent,
            name,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?))
    }

    fn check_acl<F: AsFd>(fd: F) -> io::Result<()> {
        for name in ["system.posix_acl_access", "system.posix_acl_default"] {
            match fgetxattr_query(&fd, name) {
                Ok(_) => return Err(invalid()),
                Err(error) if error == Errno::NODATA => (),
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    fn directory_owner<F: AsFd>(fd: F, uid: u32, gid: u32, mode: u32) -> io::Result<fs::Stat> {
        let stat = fstat(&fd)?;
        if FileType::from_raw_mode(stat.st_mode) != FileType::Directory
            || stat.st_uid != uid
            || stat.st_gid != gid
            || stat.st_mode & 0o7777 != mode
        {
            return Err(invalid());
        }
        check_acl(fd)?;
        Ok(stat)
    }

    fn runtime_fd() -> io::Result<File> {
        let root = file(open(
            "/",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?);
        let run = open_dir_at(root, "run")?;
        let info = fstat(&run)?;
        if FileType::from_raw_mode(info.st_mode) != FileType::Directory
            || info.st_uid != 0
            || info.st_mode & 0o022 != 0
        {
            return Err(invalid());
        }
        Ok(run)
    }

    pub(super) fn runtime_root() -> io::Result<()> {
        let run = runtime_fd()?;
        drop(run);
        Ok(())
    }

    fn entries<F: AsFd>(dir: &F) -> io::Result<BTreeSet<Vec<u8>>> {
        let mut stream = Dir::read_from(dir)?;
        let mut names = BTreeSet::new();
        for entry in &mut stream {
            let entry = entry?;
            let name = entry.file_name().to_bytes();
            if name == b"." || name == b".." {
                continue;
            }
            names.insert(name.to_vec());
            if names.len() > 2 {
                return Err(invalid());
            }
        }
        Ok(names)
    }

    fn created_directory<F: AsFd>(
        parent: F,
        name: &str,
        uid: u32,
        gid: u32,
        mode: u32,
    ) -> io::Result<File> {
        mkdirat(&parent, name, Mode::from_bits_truncate(0o700))?;
        let dir = open_dir_at(&parent, name)?;
        fchown(&dir, Some(Uid::from_raw(uid)), Some(Gid::from_raw(gid)))?;
        fchmod(&dir, Mode::from_bits_truncate(mode))?;
        directory_owner(&dir, uid, gid, mode)?;
        Ok(dir)
    }

    fn prepare(run: &File, uid: u32, gid: u32) -> io::Result<()> {
        // mkdirat fails if any entry already exists; existing directories are
        // never repaired, chmodded or removed.
        let gate = created_directory(run, GATE, 0, gid, 0o700)?;
        let sockets = created_directory(&gate, SOCKETS, uid, gid, 0o2710)?;
        if !entries(&sockets)?.is_empty() {
            return Err(invalid());
        }
        Ok(())
    }

    fn expanded(run: &File, phase: Phase, uid: u32, gid: u32) -> io::Result<(u64, u64)> {
        let gate = open_dir_at(run, GATE)?;
        let gate_mode = if phase == Phase::Check { 0o710 } else { 0o700 };
        directory_owner(&gate, 0, gid, gate_mode)?;
        let sockets = open_dir_at(&gate, SOCKETS)?;
        directory_owner(&sockets, uid, gid, 0o2710)?;
        let names = entries(&sockets)?;
        if names != BTreeSet::from([SOCKET.as_bytes().to_vec(), LOCK.as_bytes().to_vec()]) {
            return Err(invalid());
        }
        let socket = statat(&sockets, SOCKET, AtFlags::SYMLINK_NOFOLLOW)?;
        if FileType::from_raw_mode(socket.st_mode) != FileType::Socket
            || socket.st_uid != uid
            || socket.st_gid != gid
            || socket.st_mode & 0o020 == 0
        {
            return Err(invalid());
        }
        let lock = statat(&sockets, LOCK, AtFlags::SYMLINK_NOFOLLOW)?;
        if FileType::from_raw_mode(lock.st_mode) != FileType::RegularFile
            || lock.st_uid != uid
            || lock.st_mode & 0o077 != 0
        {
            return Err(invalid());
        }
        Ok((socket.st_dev, socket.st_ino))
    }

    fn check_at(run: &File, phase: Phase, uid: u32, gid: u32) -> io::Result<Option<(u64, u64)>> {
        let run_stat = fstat(run)?;
        if FileType::from_raw_mode(run_stat.st_mode) != FileType::Directory
            || run_stat.st_uid != 0
            || run_stat.st_mode & 0o022 != 0
        {
            return Err(invalid());
        }
        if phase == Phase::Prepare {
            prepare(run, uid, gid)?;
            Ok(None)
        } else {
            expanded(run, phase, uid, gid).map(Some)
        }
    }

    pub(super) fn check(phase: Phase, uid: u32, gid: u32) -> io::Result<Option<(u64, u64)>> {
        let run = runtime_fd()?;
        check_at(&run, phase, uid, gid)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::{
            fs as stdfs,
            os::unix::fs::{PermissionsExt, symlink},
        };

        #[test]
        fn prepare_creates_only_missing_gate_entries_with_exact_modes() {
            let temp = tempfile::tempdir().unwrap();
            let run = stdfs::File::open(temp.path()).unwrap();
            let uid = rustix::process::geteuid().as_raw();
            let gid = rustix::process::getegid().as_raw();
            // The helper deliberately uses root ownership, so this full prepare
            // check is run only by the root-only deployment environment.
            if uid == 0 {
                assert_eq!(check_at(&run, Phase::Prepare, uid, gid).unwrap(), None);
                let gate = open_dir_at(&run, GATE).unwrap();
                assert_eq!(
                    directory_owner(&gate, 0, gid, 0o700).unwrap().st_mode & 0o7777,
                    0o700
                );
                let sockets = open_dir_at(&gate, SOCKETS).unwrap();
                assert_eq!(
                    directory_owner(&sockets, uid, gid, 0o2710).unwrap().st_mode & 0o7777,
                    0o2710
                );
            }
        }

        #[test]
        fn prepare_refuses_existing_gate_without_changing_it() {
            let temp = tempfile::tempdir().unwrap();
            stdfs::create_dir(temp.path().join(GATE)).unwrap();
            stdfs::set_permissions(temp.path().join(GATE), stdfs::Permissions::from_mode(0o750))
                .unwrap();
            let before = stdfs::symlink_metadata(temp.path().join(GATE))
                .unwrap()
                .permissions()
                .mode()
                & 0o7777;
            let run = stdfs::File::open(temp.path()).unwrap();
            let uid = rustix::process::geteuid().as_raw();
            let gid = rustix::process::getegid().as_raw();
            assert!(check_at(&run, Phase::Prepare, uid, gid).is_err());
            let after = stdfs::symlink_metadata(temp.path().join(GATE))
                .unwrap()
                .permissions()
                .mode()
                & 0o7777;
            assert_eq!(before, after);
        }

        #[test]
        fn descriptor_open_rejects_symlink_directories() {
            let temp = tempfile::tempdir().unwrap();
            stdfs::create_dir(temp.path().join("real")).unwrap();
            symlink(temp.path().join("real"), temp.path().join("alias")).unwrap();
            let parent = stdfs::File::open(temp.path()).unwrap();
            assert!(open_dir_at(&parent, "alias").is_err());
        }
    }
}
mod roles {
    //! Fetch only login metadata. Password verifiers never leave PostgreSQL.
    use super::json_rows;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};
    use serde::Deserialize;
    use serde_json::Value;
    use std::{collections::BTreeSet, io};

    const SYSTEM: [&str; 2] = ["postgres", "supabase_admin"];
    const RESERVED: [&str; 4] = ["anon", "authenticated", "authenticator", "service_role"];
    const MAX_GRANTS: usize = 1024;
    fn refused() -> io::Error {
        io::Error::other("invalid database login policy")
    }

    pub(super) fn check_logins(names: &[String]) -> io::Result<()> {
        if !(1..=24).contains(&names.len())
            || names.iter().collect::<BTreeSet<_>>().len() != names.len()
            || names.iter().any(|name| {
                !(1..=63).contains(&name.len())
                    || !name.as_bytes()[0].is_ascii_lowercase()
                    || !name
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                    || name.starts_with("pg_")
                    || SYSTEM.contains(&name.as_str())
                    || RESERVED.contains(&name.as_str())
            })
        {
            return Err(refused());
        }
        Ok(())
    }

    pub(super) fn queries(names: &[String]) -> Vec<SelectStatement> {
        let accounts = Query::select()
            .columns([
                "rolname",
                "rolcanlogin",
                "rolsuper",
                "rolcreatedb",
                "rolcreaterole",
                "rolreplication",
                "rolinherit",
                "rolbypassrls",
            ])
            .expr_as(Expr::col("rolpassword").like("SCRAM-SHA-256$%"), "scram")
            .expr_as(
                Expr::col("rolvaliduntil")
                    .is_null()
                    .or(Expr::col("rolvaliduntil").gt(Func::cust("pg_catalog.now"))),
                "valid",
            )
            .expr_as(
                Func::cust("pg_catalog.has_database_privilege")
                    .arg(Expr::col("oid"))
                    .arg(Func::cust("pg_catalog.current_database"))
                    .arg("CONNECT"),
                "connect",
            )
            .from(("pg_catalog", "pg_authid"))
            .and_where(
                Expr::col("rolname")
                    .is_in(SYSTEM.into_iter().chain(names.iter().map(String::as_str))),
            )
            .take();
        let grants = Query::select()
            .expr_as(Expr::col(("parent", "rolname")), "parent")
            .expr_as(Expr::col(("child", "rolname")), "child")
            .columns(["admin_option", "inherit_option", "set_option"])
            .from_as(("pg_catalog", "pg_auth_members"), "membership")
            .join_as(
                JoinType::InnerJoin,
                ("pg_catalog", "pg_roles"),
                "parent",
                Expr::col(("parent", "oid")).equals(("membership", "roleid")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("pg_catalog", "pg_roles"),
                "child",
                Expr::col(("child", "oid")).equals(("membership", "member")),
            )
            .and_where(
                Expr::col(("parent", "rolname"))
                    .is_in(names.iter().cloned())
                    .or(Expr::col(("child", "rolname")).is_in(names.iter().cloned())),
            )
            .limit((MAX_GRANTS + 1) as u64)
            .take();
        vec![json_rows(accounts), json_rows(grants)]
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Account {
        rolname: String,
        rolcanlogin: bool,
        rolsuper: bool,
        rolcreatedb: bool,
        rolcreaterole: bool,
        rolreplication: bool,
        rolinherit: bool,
        rolbypassrls: bool,
        scram: bool,
        valid: bool,
        connect: bool,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Grant {
        parent: String,
        child: String,
        admin_option: bool,
        inherit_option: bool,
        set_option: bool,
    }

    pub(super) fn validate(data: &[Value], names: &[String]) -> io::Result<()> {
        let [accounts, grants] = data else {
            return Err(refused());
        };
        let accounts: Vec<Account> = Deserialize::deserialize(accounts).map_err(|_| refused())?;
        let grants: Vec<Grant> = Deserialize::deserialize(grants).map_err(|_| refused())?;
        let mut required = SYSTEM
            .into_iter()
            .chain(names.iter().map(String::as_str))
            .collect::<BTreeSet<_>>();
        for role in accounts {
            if !required.remove(role.rolname.as_str())
                || !role.rolcanlogin
                || !role.scram
                || !role.valid
                || !role.connect
                || (!SYSTEM.contains(&role.rolname.as_str())
                    && (role.rolsuper
                        || role.rolcreatedb
                        || role.rolcreaterole
                        || role.rolreplication
                        || role.rolinherit
                        || role.rolbypassrls))
            {
                return Err(refused());
            }
        }
        if !required.is_empty()
            || grants.len() > MAX_GRANTS
            || grants.iter().any(|grant| {
                !names.contains(&grant.child)
                    || !matches!(grant.parent.as_str(), "service_role" | "authenticated")
                    || grant.admin_option
                    || grant.inherit_option
                    || !grant.set_option
            })
        {
            return Err(refused());
        }
        Ok(())
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        use serde_json::json;
        #[test]
        fn only_dedicated_unique_names() {
            for n in [
                "",
                "pg_system",
                "postgres",
                "supabase_admin",
                "anon",
                "service_role",
                "9x",
                "bad-role",
                "x'",
                "\\g",
                "A",
            ] {
                assert!(check_logins(&[n.into()]).is_err());
            }
            assert!(check_logins(&["x".into(), "x".into()]).is_err());
            assert!(check_logins(&["x".repeat(64)]).is_err());
            assert!(check_logins(&["reader_1".into()]).is_ok());
        }
        #[test]
        fn missing_role_escalation_or_untrusted_grants_are_rejected() {
            let names = ["reader".to_owned()];
            let roles = ["postgres", "supabase_admin", "reader"].map(|role| {
                json!({
                    "rolname":role,"rolcanlogin":true,"scram":true,"valid":true,"connect":true,
                    "rolsuper":role=="postgres","rolcreatedb":false,"rolcreaterole":false,
                    "rolreplication":false,"rolinherit":false,"rolbypassrls":false
                })
            });
            let grant = json!({"parent":"authenticated","child":"reader","admin_option":false,"inherit_option":false,"set_option":true});
            let good = [json!(roles), json!([grant])];
            assert!(validate(&good, &names).is_ok());
            let mut bad = good.clone();
            bad[0].as_array_mut().unwrap().pop();
            assert!(validate(&bad, &names).is_err());
            for key in [
                "rolsuper",
                "rolcreatedb",
                "rolcreaterole",
                "rolreplication",
                "rolinherit",
                "rolbypassrls",
                "scram",
                "valid",
                "connect",
                "rolcanlogin",
            ] {
                let mut bad = good.clone();
                bad[0][2][key] = json!(!good[0][2][key].as_bool().unwrap());
                assert!(validate(&bad, &names).is_err());
            }
            for (key, value) in [
                ("admin_option", json!(true)),
                ("inherit_option", json!(true)),
                ("set_option", json!(false)),
                ("parent", json!("reader")),
                ("child", json!("other")),
            ] {
                let mut bad = good.clone();
                bad[1][0][key] = value;
                assert!(validate(&bad, &names).is_err());
            }
        }
    }
}
mod server;
mod settings {
    //! Read-only PostgreSQL settings and on-disk HBA policy facts.
    use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};
    use serde_json::Value;
    use std::io;

    const INVALID: &str = "native database settings or HBA policy check failed";
    pub(super) const ROWS: usize = 2;
    const MAX_HBA_RULES: usize = 256;

    fn current(name: &'static str) -> Expr {
        Func::cust("pg_catalog.current_setting").arg(name).into()
    }

    use super::json_row;
    pub(super) fn queries() -> Vec<SelectStatement> {
        let settings =
            Query::select()
                .expr_as(Func::cust("pg_catalog.current_database"), "database")
                .expr_as(Expr::custom_keyword("CURRENT_USER"), "user")
                .expr_as(current("server_version_num"), "version")
                .expr_as(current("port"), "port")
                .expr_as(current("unix_socket_group"), "socket_group")
                .expr_as(current("unix_socket_directories"), "socket_directories")
                .expr_as(current("password_encryption"), "password_encryption")
                .expr_as(
                    Func::cust("pg_catalog.current_setting")
                        .arg("cron.use_background_workers")
                        .arg(true),
                    "cron_workers",
                )
                .expr_as(
                    Expr::from(
                        Func::cust("pg_catalog.jsonb_extract_path_text")
                            .arg(Func::cust("pg_catalog.to_jsonb").arg(
                                Func::cust("pg_catalog.pg_stat_file").arg(current("hba_file")),
                            ))
                            .arg("modification"),
                    )
                    .cast_as("timestamp with time zone")
                    .lte(Func::cust("pg_catalog.pg_postmaster_start_time")),
                    "hba_fresh",
                )
                .take();

        let rule_facts = Query::select()
            .expr_as(Expr::col(("r", "type")), "type")
            .expr_as(Expr::col(("r", "database")), "database")
            .expr_as(Expr::col(("r", "user_name")), "user_name")
            .expr_as(Expr::col(("r", "auth_method")), "auth_method")
            .expr_as(
                Expr::col(("r", "file_name")).eq(current("hba_file")),
                "same_file",
            )
            .expr_as(Expr::col(("r", "error")).is_null(), "no_error")
            .from_as(("pg_catalog", "pg_hba_file_rules"), "r")
            .limit((MAX_HBA_RULES + 1) as u64)
            .take();
        let hba = Query::select()
            .expr_as(
                Func::cust("pg_catalog.json_agg").arg(Expr::col("rules")),
                "rules",
            )
            .from_subquery(rule_facts, "rules")
            .take();

        vec![json_row(settings), json_row(hba)]
    }

    pub(super) fn validate(values: &[Value], expanded: bool) -> io::Result<()> {
        if values.len() != ROWS {
            return Err(io::Error::other(INVALID));
        }
        let settings = &values[0];
        let hba = &values[1];
        if settings.get("database").and_then(Value::as_str) != Some("postgres")
            || settings.get("user").and_then(Value::as_str) != Some("supabase_admin")
            || !settings
                .get("version")
                .and_then(Value::as_str)
                .and_then(|v| v.parse::<u32>().ok())
                .is_some_and(|v| (170000..180000).contains(&v))
            || settings.get("port").and_then(Value::as_str) != Some("5432")
            || settings.get("socket_group").and_then(Value::as_str) != Some("")
            || settings.get("password_encryption").and_then(Value::as_str) != Some("scram-sha-256")
            || settings.get("cron_workers").and_then(Value::as_str) != Some("on")
            || settings.get("hba_fresh").and_then(Value::as_bool) != Some(true)
        {
            return Err(io::Error::other(INVALID));
        }
        if settings.get("socket_directories").and_then(Value::as_str)
            != Some(super::server::socket_directories(expanded).as_str())
        {
            return Err(io::Error::other(INVALID));
        }
        let rules = hba
            .get("rules")
            .and_then(Value::as_array)
            .filter(|rules| !rules.is_empty() && rules.len() <= MAX_HBA_RULES)
            .ok_or_else(|| io::Error::other(INVALID))?;
        let expected_all = serde_json::json!(["all"]);
        let expected_replication = serde_json::json!(["replication"]);
        let mut has_unrestricted_local = false;
        for rule in rules {
            if rule.get("no_error").and_then(Value::as_bool) != Some(true)
                || rule.get("same_file").and_then(Value::as_bool) != Some(true)
            {
                return Err(io::Error::other(INVALID));
            }
            if rule.get("type").and_then(Value::as_str) != Some("local") {
                continue;
            }
            let database_value = rule.get("database");
            let user_name_value = rule.get("user_name");
            let auth_method = rule.get("auth_method").and_then(Value::as_str);
            if database_value == Some(&expected_all)
                && user_name_value == Some(&expected_all)
                && auth_method == Some("scram-sha-256")
            {
                has_unrestricted_local = true;
            }
            let _databases = database_value
                .and_then(Value::as_array)
                .ok_or_else(|| io::Error::other(INVALID))?;
            let _user_names = user_name_value
                .and_then(Value::as_array)
                .ok_or_else(|| io::Error::other(INVALID))?;
            let auth_method = auth_method.ok_or_else(|| io::Error::other(INVALID))?;
            if !matches!(auth_method, "scram-sha-256" | "reject") {
                return Err(io::Error::other(INVALID));
            }
            let allowed_reject =
                auth_method == "reject" && database_value == Some(&expected_replication);
            if auth_method == "reject" && !allowed_reject {
                return Err(io::Error::other(INVALID));
            }
        }
        if !has_unrestricted_local {
            return Err(io::Error::other(INVALID));
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn query_set_is_fixed_and_reads_reviewed_pg_catalog_facts() {
            let statements = queries();
            assert_eq!(statements.len(), ROWS);
            let settings = statements[0].to_string(PostgresQueryBuilder);
            let hba = statements[1].to_string(PostgresQueryBuilder);
            assert!(settings.contains("server_version_num"));
            assert!(settings.contains("cron.use_background_workers"));
            assert!(settings.contains("CURRENT_USER"));
            assert!(hba.contains("pg_hba_file_rules"));
            assert!(settings.contains("pg_stat_file"));
            assert!(hba.contains("json_agg"));
            assert!(hba.contains("file_name"));
        }

        #[test]
        fn validator_requires_all_facts_and_fixed_result_count() {
            let settings = serde_json::json!({
                "database": "postgres", "user": "supabase_admin", "version": "170000",
                "port": "5432", "socket_group": "",
                "socket_directories": "/var/run/postgresql",
                "password_encryption": "scram-sha-256", "cron_workers": "on",
                "hba_fresh": true
            });
            let hba = serde_json::json!({"rules": [
                {"type":"local", "database":["all"], "user_name":["all"],
                 "auth_method":"scram-sha-256", "same_file":true, "no_error":true}
            ]});
            assert!(validate(&[settings.clone(), hba.clone()], false).is_ok());
            assert!(validate(std::slice::from_ref(&settings), false).is_err());
            let mut bad = hba;
            bad["rules"][0]["auth_method"] = Value::String("trust".into());
            assert!(validate(&[settings, bad], false).is_err());
        }
    }
}
mod system {
    use std::{
        io::{self, Read, Write},
        os::fd::AsFd,
        process::{Child, Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};

    const GROUP: &str = "luminovia-db-clients";
    const MAX_OUTPUT: usize = 1024 * 1024;
    const MAX_INPUT: usize = 1024 * 1024;
    const DEADLINE: Duration = Duration::from_secs(15);

    fn unavailable() -> io::Error {
        io::Error::other("Socket preflight unavailable. Keep native services stopped.")
    }

    fn nonblocking(fd: impl AsFd) -> io::Result<()> {
        let flags = fcntl_getfl(&fd)?;
        fcntl_setfl(fd, flags | OFlags::NONBLOCK)?;
        Ok(())
    }

    fn capture(child: &mut Child, mut input: &[u8]) -> io::Result<String> {
        let mut reader = child.stdout.take().ok_or_else(unavailable)?;
        let mut writer = child.stdin.take();
        if let Some(writer) = &writer {
            nonblocking(writer)?;
        }
        nonblocking(&reader)?;
        let mut output = Vec::new();
        let mut buffer = [0; 8192];
        let deadline = Instant::now() + DEADLINE;
        let mut eof = false;
        loop {
            if Instant::now() >= deadline {
                return Err(unavailable());
            }
            let mut progressed = false;
            if input.is_empty() {
                writer.take();
            } else {
                let writer = writer.as_mut().ok_or_else(unavailable)?;
                match writer.write(input) {
                    Ok(0) => return Err(unavailable()),
                    Ok(sent) => {
                        input = &input[sent..];
                        progressed = true;
                    }
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                        ) => {}
                    Err(_) => return Err(unavailable()),
                }
            }
            if !eof {
                match reader.read(&mut buffer) {
                    Ok(0) => {
                        eof = true;
                        progressed = true;
                    }
                    Ok(received) => {
                        if received > MAX_OUTPUT - output.len() {
                            return Err(unavailable());
                        }
                        output.extend_from_slice(&buffer[..received]);
                        progressed = true;
                    }
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                        ) => {}
                    Err(_) => return Err(unavailable()),
                }
            }
            if eof && let Some(status) = child.try_wait().map_err(|_| unavailable())? {
                if !status.success() || !input.is_empty() {
                    return Err(unavailable());
                }
                return String::from_utf8(output)
                    .map(|text| text.trim().to_owned())
                    .map_err(|_| unavailable());
            }
            if !progressed {
                thread::sleep(Duration::from_millis(5));
            }
        }
    }

    fn run(mut command: Command, input: Option<&[u8]>) -> io::Result<String> {
        if input.is_some_and(|input| input.len() > MAX_INPUT) {
            return Err(unavailable());
        }
        let mut child = command
            .env_clear()
            .envs([
                ("PATH", "/usr/bin:/bin"),
                ("HOME", "/root"),
                ("LC_ALL", "C"),
            ])
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| unavailable())?;
        let result = capture(&mut child, input.unwrap_or_default());
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result.map_err(|_| unavailable())
    }

    pub(super) fn docker(args: &[&str], input: Option<&[u8]>) -> io::Result<String> {
        let mut command = Command::new("/usr/bin/docker");
        command.arg("--host=unix:///var/run/docker.sock").args(args);
        run(command, input)
    }

    fn getent(args: &[&str]) -> io::Result<String> {
        let mut command = Command::new("/usr/bin/getent");
        command.args(args);
        run(command, None)
    }

    fn dedicated_group(group: &str, passwd: &str) -> io::Result<u32> {
        let invalid = || io::Error::other("Use a dedicated empty socket group.");
        let mut fields = group.split(':');
        if group.contains('\n') || fields.next() != Some(GROUP) || fields.next().is_none() {
            return Err(invalid());
        }
        let gid = fields
            .next()
            .and_then(|field| field.parse::<u32>().ok())
            .ok_or_else(invalid)?;
        if matches!(gid, 0 | 65534 | u32::MAX)
            || fields.next() != Some("")
            || fields.next().is_some()
            || passwd.is_empty()
        {
            return Err(invalid());
        }
        for line in passwd.lines() {
            let mut fields = line.split(':');
            let primary = fields
                .nth(3)
                .and_then(|field| field.parse::<u32>().ok())
                .ok_or_else(invalid)?;
            if primary == gid || fields.count() != 3 {
                return Err(invalid());
            }
        }
        Ok(gid)
    }

    pub(super) fn group() -> io::Result<u32> {
        if !rustix::process::geteuid().is_root() {
            return Err(io::Error::other("Root operator required."));
        }
        let group = getent(&["group", GROUP])?;
        let passwd = getent(&["passwd"])?;
        dedicated_group(&group, &passwd)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn only_dedicated_empty_groups_pass() {
            let passwd = "root:x:0:0:root:/root:/bin/bash\npostgres:x:234:234::/var/lib/postgres:/usr/sbin/nologin";
            assert_eq!(
                dedicated_group("luminovia-db-clients:x:236:", passwd).unwrap(),
                236
            );
            for group in [
                "luminovia-db-clients:x:236:someone",
                "luminovia-db-clients:x:234:",
                "luminovia-db-clients:x:0:",
                "luminovia-db-clients:x:65534:",
                "other-group:x:236:",
                "luminovia-db-clients:x:236:\nother-group:x:237:",
            ] {
                assert!(dedicated_group(group, passwd).is_err(), "{group}");
            }
            assert!(
                dedicated_group("luminovia-db-clients:x:236:", "invalid user inventory").is_err()
            );
        }
    }
}
use gate::Phase;
use sea_query::{
    Expr, ExprTrait, Func, PostgresQueryBuilder, Query, SelectStatement, Value as Param,
};
use serde_json::Value;
use std::{ffi::OsString, io};

const ERROR: &str = "Database socket preflight failed. Keep native services stopped.";
const OPTIONS: &str = "-c search_path=pg_catalog -c default_transaction_read_only=on -c default_transaction_isolation=serializable -c statement_timeout=5000";
fn refused() -> io::Error {
    io::Error::other(ERROR)
}

fn json_row(row: SelectStatement) -> SelectStatement {
    Query::select()
        .expr(Func::cust("pg_catalog.row_to_json").arg(Expr::col("facts")))
        .from_subquery(row, "facts")
        .take()
}
fn json_rows(rows: SelectStatement) -> SelectStatement {
    Query::select()
        .expr(Func::if_null(
            Func::cust("pg_catalog.json_agg").arg(Expr::col("facts")),
            Expr::val("[]").cast_as("json"),
        ))
        .from_subquery(rows, "facts")
        .take()
}

// Use PostgreSQL 17 psql's extended protocol to keep all data out of query
// text even before the additional Unix socket is available. Only controlled,
// single-line parameters are permitted in this private stdin stream.
fn bind(query: SelectStatement, script: &mut String) -> io::Result<()> {
    let (text, params) = query.build(PostgresQueryBuilder);
    if text.contains([';', '\\', '\r', '\n']) {
        return Err(refused());
    }
    script.push_str(&text);
    if !params.0.is_empty() {
        script.push_str("\n\\bind");
        for param in params.0 {
            let value = match param {
                Param::String(Some(s)) => s,
                Param::Int(Some(n)) => n.to_string(),
                Param::BigUnsigned(Some(n)) => n.to_string(),
                Param::Bool(Some(v)) => v.to_string(),
                _ => return Err(refused()),
            };
            if value.contains(['\\', '\'', '\0', '\r', '\n', '`']) {
                return Err(refused());
            }
            script.push_str(" '");
            script.push_str(&value);
            script.push('\'');
        }
    }
    script.push_str("\n\\g\n");
    Ok(())
}
fn policy(names: &[String]) -> io::Result<String> {
    roles::check_logins(names)?;
    let mut script = String::new();
    for query in settings::queries().into_iter().chain(roles::queries(names)) {
        bind(query, &mut script)?;
    }
    Ok(script)
}

fn decode(raw: &str) -> io::Result<Vec<Value>> {
    // PostgreSQL may put newlines inside JSON aggregates.
    serde_json::Deserializer::from_str(raw)
        .into_iter::<Value>()
        .take(settings::ROWS + 3)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| refused())
}

fn validate(raw: &str, names: &[String], expanded: bool) -> io::Result<()> {
    let rows = decode(raw)?;
    let (facts, logins) = rows.split_at_checked(settings::ROWS).ok_or_else(refused)?;
    settings::validate(facts, expanded)?;
    roles::validate(logins, names)
}

fn guard(phase: Phase, names: &[String]) -> io::Result<()> {
    if !rustix::process::geteuid().is_root() {
        return Err(refused());
    }
    let expanded = phase != Phase::Prepare;
    let input = policy(names)?;
    let gid = system::group()?;
    gate::runtime_root()?;
    let db = server::inspect(expanded)?;
    let output = system::docker(
        &[
            "exec",
            "-i",
            "--env",
            &format!("PGOPTIONS={OPTIONS}"),
            "--env",
            "PGCONNECT_TIMEOUT=5",
            &db.id,
            "psql",
            "-XwqAt",
            "-h",
            server::INTERNAL,
            "-p",
            "5432",
            "-U",
            "supabase_admin",
            "-d",
            "postgres",
            "-v",
            "ON_ERROR_STOP=1",
            "--single-transaction",
            "--file=-",
        ],
        Some(input.as_bytes()),
    )?;
    validate(&output, names, expanded)?;
    db.verify_pid()?;
    if let Some(identity) = gate::check(phase, db.uid, gid)?
        && db.socket_identity()? != identity
    {
        return Err(refused());
    }
    db.verify_pid()
}

pub(crate) fn run(args: &[OsString]) -> Result<(), &'static str> {
    let Some((flag, names)) = args.split_first() else {
        return Err(ERROR);
    };
    let phase = match flag.to_str() {
        Some("--prepare") => Phase::Prepare,
        Some("--verify") => Phase::Verify,
        Some("--check") => Phase::Check,
        _ => return Err(ERROR),
    };
    let names = names
        .iter()
        .map(|name| name.to_str().map(str::to_owned).ok_or(ERROR))
        .collect::<Result<Vec<_>, _>>()?;
    guard(phase, &names).map_err(|_| ERROR)?;
    println!("native-database-socket-v1");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_incomplete_inputs_and_meta_commands() {
        let names = ["luminovia_reader".to_owned()];
        let script = policy(&names).unwrap();
        assert_eq!(script.matches("\n\\g\n").count(), 4);
        for line in script.lines().filter(|l| l.contains("luminovia_reader")) {
            assert!(line.starts_with("\\bind "));
        }
        assert!(policy(&["x\n\\quit".to_owned()]).is_err());
        assert!(validate("{}\n{}", &names, false).is_err());
        assert!(run(&["--invalid".into()]).is_err());
    }
    #[test]
    #[ignore = "requires isolated PostgreSQL 17 SCRAM fixture with dedicated luminovia_reader"]
    fn postgres17_socket() {
        use std::{
            io::Write,
            process::{Command, Stdio},
        };
        let path = std::env::var("LUMINOVIA_TEST_SOCKET_DIRECTORY").unwrap();
        assert!(std::path::Path::new(&path).is_absolute());
        let names = ["luminovia_reader".to_owned()];
        let mut child = Command::new("psql")
            .env("PGOPTIONS", OPTIONS)
            .args([
                "-XwqAt",
                "-h",
                &path,
                "-p",
                "5432",
                "-U",
                "supabase_admin",
                "-d",
                "postgres",
                "-v",
                "ON_ERROR_STOP=1",
                "--single-transaction",
                "--file=-",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(policy(&names).unwrap().as_bytes())
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success());
        let raw = String::from_utf8(result.stdout).unwrap();
        assert!(validate(&raw, &names, false).is_err());
        let mut rows = decode(&raw).unwrap();
        assert_eq!(rows[0]["socket_directories"], path);
        rows[0]["socket_directories"] = Value::String(server::socket_directories(false));
        settings::validate(&rows[..settings::ROWS], false).unwrap();
        roles::validate(&rows[settings::ROWS..], &names).unwrap();
        assert!(roles::validate(&rows[settings::ROWS..], &["missing".into()]).is_err());
    }
}
