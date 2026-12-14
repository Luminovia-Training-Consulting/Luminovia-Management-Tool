//! All mutation DAOs use the same login and privilege boundary. Only the
//! offline installer sees these descriptors. HTTP data never enters the DDL.
use std::io::{self, Write};

pub(super) type Definition = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

pub(super) struct Commands<'a, W> {
    out: &'a mut W,
    gate: String,
    enabled: bool,
    names: std::collections::BTreeSet<String>,
}
impl<'a, W: Write> Commands<'a, W> {
    pub(super) fn new(out: &'a mut W, login: Option<&str>) -> Self {
        Self {
            out,
            gate: login.map_or_else(|| "false".into(), |s| format!("session_user='{s}'::name")),
            enabled: login.is_some(),
            names: Default::default(),
        }
    }
    pub(super) fn reserve(&mut self, name: &str) -> io::Result<()> {
        super::ordering::name(name)?;
        if !self.names.insert(name.into()) {
            return Err(super::ordering::duplicate(name));
        }
        Ok(())
    }
    pub(super) fn guard(&mut self, name: &str, permission: &str) -> io::Result<()> {
        self.reserve(name)?;
        let gate = &self.gate;
        writeln!(
            self.out,
            "create or replace view private.{name} with (security_barrier=true) as
        select {gate} and ({permission}) as allowed;
        revoke all on private.{name} from public,anon,service_role,authenticated;
        grant select on private.{name} to authenticated;"
        )
    }
    pub(super) fn install(
        &mut self,
        prefix: &str,
        permission: &str,
        definitions: &[Definition],
    ) -> io::Result<()> {
        for &(suffix, fields, table, restriction, permissions) in definitions {
            let name = format!("{prefix}{suffix}");
            self.reserve(&name)?;
            let gate = &self.gate;
            writeln!(
                self.out,
                "create or replace view private.{name} with (security_barrier=true) as
                select {fields} from {table}
                where {gate} and ({permission}) and ({restriction}) with local check option;
                revoke all on private.{name} from public,anon,service_role,authenticated;"
            )?;
            super::admin_activity::source(
                self.out,
                gate,
                permission,
                &name,
                (suffix, fields, table, restriction, permissions),
                self.enabled,
            )?;
            super::writers::activity_view(
                self.out,
                gate,
                permission,
                &name,
                (suffix, fields, table, restriction, permissions),
                self.enabled,
            )?;
            if self.enabled {
                writeln!(
                    self.out,
                    "grant {permissions} on private.{name} to authenticated;"
                )?;
            }
        }
        Ok(())
    }
}
