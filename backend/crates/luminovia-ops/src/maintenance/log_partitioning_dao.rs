//! Offline PostgreSQL 17 DDL emitter for monthly range partitioning on FK-free
//! append-only log tables (`public.audit_events`, `private.administration_activity`).
//! Contains zero SQLx calls; operators run the emitted DDL outside any
//! transaction block (`psql -v ON_ERROR_STOP=1 -f <file>`).

use jiff::{Span, Timestamp, civil::Date, tz::TimeZone};
use std::io::{self, Write};

pub(crate) const DEFAULT_MONTHS_AHEAD: u8 = 6;
pub(crate) const DEFAULT_RETENTION_MONTHS: u16 = 24;

const MIN_MONTHS_AHEAD: u8 = 1;
const MAX_MONTHS_AHEAD: u8 = 24;
const MIN_RETENTION_MONTHS: u16 = 6;
const MAX_RETENTION_MONTHS: u16 = 120;
const MIN_START_YEAR: i16 = 1970;
const MAX_START_YEAR: i16 = 9999;

const TARGET_TABLES: &[(&str, &str)] = &[
    ("public", "audit_events"),
    ("private", "administration_activity"),
];

const HEADER: &str = "\
-- Luminovia PostgreSQL 17 monthly range partitioning DDL for FK-free append-only log tables.\n\
-- Target tables: public.audit_events, private.administration_activity\n\
-- Run outside a transaction block: psql -v ON_ERROR_STOP=1 -f <file>\n\
-- All partition creation and RLS statements are idempotent.\n\
-- Initial cutover from an unpartitioned heap table requires a planned maintenance window:\n\
--   1. Run Section 1 (inbound FK pre-flight check).\n\
--   2. Rename each existing table to <schema>.<table>_legacy.\n\
--   3. Create partitioned parent <schema>.<table> with LIKE <schema>.<table>_legacy\n\
--      INCLUDING DEFAULTS INCLUDING STORAGE INCLUDING COMMENTS, primary key (id, created_at),\n\
--      and PARTITION BY RANGE (created_at).\n\
--   4. Run Sections 2-3 to create monthly + default partitions, enable RLS, and replay policies.\n\
--   5. Backfill rows and replay grants, indexes, and triggers from <schema>.<table>_legacy.\n\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PartitionConfig {
    pub(crate) start_year: i16,
    pub(crate) start_month: i8,
    pub(crate) months_ahead: u8,
    pub(crate) retention_months: u16,
}

impl PartitionConfig {
    pub(crate) fn for_current_utc() -> Result<Self, &'static str> {
        let date = TimeZone::UTC.to_datetime(Timestamp::now()).date();
        let cfg = Self {
            start_year: date.year(),
            start_month: date.month(),
            months_ahead: DEFAULT_MONTHS_AHEAD,
            retention_months: DEFAULT_RETENTION_MONTHS,
        };
        cfg.validate()?;
        Ok(cfg)
    }

    pub(crate) fn validate(&self) -> Result<Date, &'static str> {
        if !(MIN_START_YEAR..=MAX_START_YEAR).contains(&self.start_year) {
            return Err("invalid start_year: expected 1970..=9999");
        }
        if !(MIN_MONTHS_AHEAD..=MAX_MONTHS_AHEAD).contains(&self.months_ahead) {
            return Err("invalid months_ahead: expected 1..=24");
        }
        if !(MIN_RETENTION_MONTHS..=MAX_RETENTION_MONTHS).contains(&self.retention_months) {
            return Err("invalid retention_months: expected 6..=120");
        }
        Date::new(self.start_year, self.start_month, 1)
            .map_err(|_| "invalid start_year or start_month")
    }
}

fn emit_fk_preflight<W: Write>(out: &mut W) -> io::Result<()> {
    writeln!(
        out,
        "-- Section 1: Pre-flight guard verifying zero inbound foreign keys reference target tables.\n\
DO $$\n\
DECLARE\n\
  v_fk text;\n\
BEGIN\n\
  SELECT format(\n\
           '%I.%I.%I -> %s',\n\
           ns.nspname,\n\
           cls.relname,\n\
           con.conname,\n\
           con.confrelid::regclass\n\
         )\n\
    INTO v_fk\n\
    FROM pg_catalog.pg_constraint con\n\
    JOIN pg_catalog.pg_class cls ON cls.oid = con.conrelid\n\
    JOIN pg_catalog.pg_namespace ns ON ns.oid = cls.relnamespace\n\
   WHERE con.contype = 'f'\n\
     AND con.confrelid IN (\n\
       pg_catalog.to_regclass('public.audit_events'),\n\
       pg_catalog.to_regclass('private.administration_activity')\n\
     )\n\
   LIMIT 1;\n\
\n\
  IF v_fk IS NOT NULL THEN\n\
    RAISE EXCEPTION 'Cannot partition log table with inbound foreign key: %', v_fk;\n\
  END IF;\n\
END\n\
$$;\n"
    )
}

fn emit_monthly_partitions<W: Write>(
    out: &mut W,
    schema: &str,
    table: &str,
    start_date: Date,
    months_ahead: u8,
) -> io::Result<()> {
    let one_month = Span::new()
        .try_months(1)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid month span"))?;
    for offset in 0..i64::from(months_ahead) {
        let offset_span = Span::new()
            .try_months(offset)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid month offset"))?;
        let from = start_date
            .checked_add(offset_span)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "partition date overflow"))?;
        let to = from
            .checked_add(one_month)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "partition date overflow"))?;
        let partition_name = format!("{table}_{:04}_{:02}", from.year(), from.month());
        if partition_name.len() > 63 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "partition name exceeds PostgreSQL 63-byte identifier limit",
            ));
        }
        writeln!(
            out,
            "CREATE TABLE IF NOT EXISTS {schema}.{partition_name}\n\
  PARTITION OF {schema}.{table}\n\
  FOR VALUES FROM ('{:04}-{:02}-01 00:00:00+00') TO ('{:04}-{:02}-01 00:00:00+00');",
            from.year(),
            from.month(),
            to.year(),
            to.month(),
        )?;
        writeln!(
            out,
            "ALTER TABLE {schema}.{partition_name} ENABLE ROW LEVEL SECURITY;"
        )?;
    }

    let default_name = format!("{table}_default");
    if default_name.len() > 63 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "default partition name exceeds PostgreSQL 63-byte identifier limit",
        ));
    }
    writeln!(
        out,
        "CREATE TABLE IF NOT EXISTS {schema}.{default_name}\n\
  PARTITION OF {schema}.{table} DEFAULT;"
    )?;
    writeln!(
        out,
        "ALTER TABLE {schema}.{default_name} ENABLE ROW LEVEL SECURITY;"
    )?;
    Ok(())
}

fn emit_rls_and_policy_replay<W: Write>(out: &mut W, schema: &str, table: &str) -> io::Result<()> {
    let legacy = format!("{table}_legacy");
    writeln!(
        out,
        "\n-- Section 3 ({schema}.{table}): Enable RLS and replay existing least-privilege policies.\n\
ALTER TABLE {schema}.{table} ENABLE ROW LEVEL SECURITY;\n\
\n\
DO $$\n\
DECLARE\n\
  pol record;\n\
  v_roles text;\n\
  v_stmt text;\n\
BEGIN\n\
  IF pg_catalog.to_regclass('{schema}.{legacy}') IS NULL THEN\n\
    RETURN;\n\
  END IF;\n\
  FOR pol IN\n\
    SELECT policyname, permissive, cmd, roles, qual, with_check\n\
      FROM pg_catalog.pg_policies\n\
     WHERE schemaname = '{schema}'\n\
       AND tablename = '{legacy}'\n\
     ORDER BY policyname\n\
  LOOP\n\
    IF EXISTS (\n\
      SELECT 1\n\
        FROM pg_catalog.pg_policies existing\n\
       WHERE existing.schemaname = '{schema}'\n\
         AND existing.tablename = '{table}'\n\
         AND existing.policyname = pol.policyname\n\
    ) THEN\n\
      CONTINUE;\n\
    END IF;\n\
    IF pol.qual IS NULL AND pol.with_check IS NULL THEN\n\
      RAISE EXCEPTION 'Refusing to replay unconstrained policy % on {schema}.{table}', pol.policyname;\n\
    END IF;\n\
    SELECT COALESCE(\n\
             string_agg(\n\
               CASE WHEN r = 'public' THEN 'PUBLIC' ELSE quote_ident(r) END,\n\
               ', '\n\
             ),\n\
             'PUBLIC'\n\
           )\n\
      INTO v_roles\n\
      FROM unnest(pol.roles) AS r;\n\
    v_stmt := format(\n\
      'CREATE POLICY %I ON %I.%I AS %s FOR %s TO %s',\n\
      pol.policyname,\n\
      '{schema}',\n\
      '{table}',\n\
      pol.permissive,\n\
      pol.cmd,\n\
      v_roles\n\
    );\n\
    IF pol.qual IS NOT NULL THEN\n\
      v_stmt := v_stmt || format(' USING (%s)', pol.qual);\n\
    END IF;\n\
    IF pol.with_check IS NOT NULL THEN\n\
      v_stmt := v_stmt || format(' WITH CHECK (%s)', pol.with_check);\n\
    END IF;\n\
    EXECUTE v_stmt;\n\
  END LOOP;\n\
END\n\
$$;\n"
    )
}

fn emit_retention_helper<W: Write>(
    out: &mut W,
    start_date: Date,
    retention_months: u16,
) -> io::Result<()> {
    let retention_span = Span::new()
        .try_months(i64::from(retention_months))
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid retention_months"))?;
    let cutoff = start_date.checked_sub(retention_span).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "retention cutoff date overflow",
        )
    })?;
    writeln!(
        out,
        "-- Section 4: Optional retention helper (commented out for manual operator review).\n\
-- Run outside a transaction block (psql -v ON_ERROR_STOP=1) after verifying archival export.\n\
-- Retention window: {retention_months} month(s); detach partitions strictly older than {:04}-{:02}-01 00:00:00+00.\n\
-- Never detach the catch-all *_default partition.\n\
-- Inspect candidate child partitions:\n\
-- SELECT pn.nspname, p.relname AS parent_table, c.relname AS partition_name,\n\
--        pg_catalog.pg_get_expr(c.relpartbound, c.oid) AS bound_expr\n\
--   FROM pg_catalog.pg_inherits i\n\
--   JOIN pg_catalog.pg_class p ON p.oid = i.inhparent\n\
--   JOIN pg_catalog.pg_namespace pn ON pn.oid = p.relnamespace\n\
--   JOIN pg_catalog.pg_class c ON c.oid = i.inhrelid\n\
--  WHERE (pn.nspname, p.relname) IN (\n\
--          ('public', 'audit_events'),\n\
--          ('private', 'administration_activity')\n\
--        )\n\
--    AND c.relname <> p.relname || '_default'\n\
--  ORDER BY pn.nspname, p.relname, c.relname;",
        cutoff.year(),
        cutoff.month(),
    )?;
    for &(schema, table) in TARGET_TABLES {
        writeln!(
            out,
            "-- Partitions strictly older than {table}_{:04}_{:02} may be detached concurrently:\n\
-- ALTER TABLE {schema}.{table} DETACH PARTITION {schema}.{table}_YYYY_MM CONCURRENTLY;",
            cutoff.year(),
            cutoff.month(),
        )?;
    }
    Ok(())
}

pub(crate) fn emit<W: Write>(out: &mut W, cfg: &PartitionConfig) -> io::Result<()> {
    let start_date = cfg
        .validate()
        .map_err(|msg| io::Error::new(io::ErrorKind::InvalidInput, msg))?;
    out.write_all(HEADER.as_bytes())?;
    emit_fk_preflight(out)?;
    for &(schema, table) in TARGET_TABLES {
        writeln!(
            out,
            "-- Section 2 ({schema}.{table}): Monthly range partitions on created_at and default catch-all."
        )?;
        emit_monthly_partitions(out, schema, table, start_date, cfg.months_ahead)?;
        emit_rls_and_policy_replay(out, schema, table)?;
    }
    emit_retention_helper(out, start_date, cfg.retention_months)
}

pub(crate) fn run() -> Result<(), &'static str> {
    let cfg = PartitionConfig::for_current_utc()?;
    emit(&mut io::stdout().lock(), &cfg).map_err(|_| "cannot emit log partitioning DDL")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emit_to_string(cfg: &PartitionConfig) -> Result<String, Box<dyn std::error::Error>> {
        let mut buf = Vec::new();
        emit(&mut buf, cfg)?;
        Ok(String::from_utf8(buf)?)
    }

    #[test]
    fn emits_fk_guard_rls_policy_replay_and_safe_retention()
    -> Result<(), Box<dyn std::error::Error>> {
        let cfg = PartitionConfig {
            start_year: 2026,
            start_month: 12,
            months_ahead: 3,
            retention_months: 24,
        };
        let sql = emit_to_string(&cfg)?;
        let lower = sql.to_ascii_lowercase();

        assert!(sql.contains("pg_catalog.pg_constraint"));
        assert!(sql.contains("con.contype = 'f'"));
        assert!(sql.contains("con.confrelid IN"));
        assert!(
            sql.contains("RAISE EXCEPTION 'Cannot partition log table with inbound foreign key")
        );

        assert!(sql.contains("ALTER TABLE public.audit_events ENABLE ROW LEVEL SECURITY;"));
        assert!(
            sql.contains("ALTER TABLE private.administration_activity ENABLE ROW LEVEL SECURITY;")
        );
        assert!(sql.contains("pg_catalog.pg_policies"));
        assert!(sql.contains("audit_events_legacy"));
        assert!(sql.contains("administration_activity_legacy"));

        let permissive_using = ["using ", "(true)"].concat();
        let permissive_check = ["with check ", "(true)"].concat();
        assert!(!lower.contains(&permissive_using));
        assert!(!lower.contains(&permissive_check));
        assert!(!sql.contains("BEGIN;"));
        assert!(!sql.contains("COMMIT;"));
        assert!(!sql.contains("sqlx::query"));

        assert!(sql.contains("public.audit_events_2026_12"));
        assert!(
            sql.contains(
                "FOR VALUES FROM ('2026-12-01 00:00:00+00') TO ('2027-01-01 00:00:00+00');"
            )
        );
        assert!(sql.contains("public.audit_events_2027_01"));
        assert!(
            sql.contains(
                "FOR VALUES FROM ('2027-01-01 00:00:00+00') TO ('2027-02-01 00:00:00+00');"
            )
        );
        assert!(sql.contains("public.audit_events_2027_02"));
        assert!(
            sql.contains(
                "FOR VALUES FROM ('2027-02-01 00:00:00+00') TO ('2027-03-01 00:00:00+00');"
            )
        );
        assert!(sql.contains("public.audit_events_default"));
        assert!(sql.contains("private.administration_activity_2026_12"));
        assert!(sql.contains("private.administration_activity_2027_01"));
        assert!(sql.contains("private.administration_activity_2027_02"));
        assert!(sql.contains("private.administration_activity_default"));

        assert_eq!(
            sql.lines()
                .filter(|line| line.starts_with("CREATE TABLE IF NOT EXISTS "))
                .count(),
            2 * (usize::from(cfg.months_ahead) + 1)
        );
        assert!(sql.contains(
            "-- ALTER TABLE public.audit_events DETACH PARTITION public.audit_events_YYYY_MM CONCURRENTLY;"
        ));
        assert!(sql.contains(
            "-- ALTER TABLE private.administration_activity DETACH PARTITION private.administration_activity_YYYY_MM CONCURRENTLY;"
        ));
        assert!(sql.contains("strictly older than 2024-12-01 00:00:00+00"));
        assert!(
            sql.lines()
                .filter(|line| line.contains("DETACH PARTITION"))
                .all(|line| line.starts_with("-- "))
        );
        Ok(())
    }

    #[test]
    fn handles_dec_jan_rollover_and_leap_year_boundaries() -> Result<(), Box<dyn std::error::Error>>
    {
        assert_eq!(Date::new(2024, 2, 1)?.days_in_month(), 29);
        assert_eq!(Date::new(2026, 2, 1)?.days_in_month(), 28);
        assert_eq!(Date::new(2000, 2, 1)?.days_in_month(), 29);
        assert_eq!(Date::new(2100, 2, 1)?.days_in_month(), 28);

        let leap_sql = emit_to_string(&PartitionConfig {
            start_year: 2024,
            start_month: 1,
            months_ahead: 3,
            retention_months: 12,
        })?;
        assert!(
            leap_sql.contains(
                "FOR VALUES FROM ('2024-02-01 00:00:00+00') TO ('2024-03-01 00:00:00+00');"
            )
        );
        assert!(leap_sql.contains("strictly older than 2023-01-01 00:00:00+00"));

        let rollover_sql = emit_to_string(&PartitionConfig {
            start_year: 2027,
            start_month: 11,
            months_ahead: 4,
            retention_months: 13,
        })?;
        assert!(rollover_sql.contains("public.audit_events_2027_11"));
        assert!(rollover_sql.contains("public.audit_events_2027_12"));
        assert!(rollover_sql.contains("public.audit_events_2028_01"));
        assert!(rollover_sql.contains("public.audit_events_2028_02"));
        assert!(
            rollover_sql.contains(
                "FOR VALUES FROM ('2028-02-01 00:00:00+00') TO ('2028-03-01 00:00:00+00');"
            )
        );
        assert!(rollover_sql.contains("strictly older than 2026-10-01 00:00:00+00"));
        Ok(())
    }

    #[test]
    fn rejects_invalid_config_bounds() {
        let invalid_cases = [
            PartitionConfig {
                start_year: 2026,
                start_month: 1,
                months_ahead: 0,
                retention_months: 24,
            },
            PartitionConfig {
                start_year: 2026,
                start_month: 1,
                months_ahead: 25,
                retention_months: 24,
            },
            PartitionConfig {
                start_year: 2026,
                start_month: 1,
                months_ahead: 6,
                retention_months: 5,
            },
            PartitionConfig {
                start_year: 2026,
                start_month: 1,
                months_ahead: 6,
                retention_months: 121,
            },
            PartitionConfig {
                start_year: 2026,
                start_month: 0,
                months_ahead: 6,
                retention_months: 24,
            },
            PartitionConfig {
                start_year: 2026,
                start_month: 13,
                months_ahead: 6,
                retention_months: 24,
            },
            PartitionConfig {
                start_year: 1969,
                start_month: 12,
                months_ahead: 6,
                retention_months: 24,
            },
        ];
        for cfg in invalid_cases {
            assert!(
                cfg.validate().is_err(),
                "expected validate error for {cfg:?}"
            );
            let mut buf = Vec::new();
            assert!(
                emit(&mut buf, &cfg).is_err(),
                "expected emit error for {cfg:?}"
            );
        }

        for cfg in [
            PartitionConfig {
                start_year: 2026,
                start_month: 1,
                months_ahead: 1,
                retention_months: 6,
            },
            PartitionConfig {
                start_year: 2026,
                start_month: 12,
                months_ahead: 24,
                retention_months: 120,
            },
        ] {
            assert!(cfg.validate().is_ok(), "expected valid config {cfg:?}");
            let mut buf = Vec::new();
            assert!(emit(&mut buf, &cfg).is_ok(), "expected emit ok for {cfg:?}");
        }
    }

    #[test]
    fn current_utc_defaults_are_valid_and_emit() -> Result<(), Box<dyn std::error::Error>> {
        let cfg = PartitionConfig::for_current_utc()?;
        assert_eq!(cfg.months_ahead, DEFAULT_MONTHS_AHEAD);
        assert_eq!(cfg.retention_months, DEFAULT_RETENTION_MONTHS);
        let sql = emit_to_string(&cfg)?;
        assert!(sql.contains("public.audit_events_default"));
        assert!(sql.contains("private.administration_activity_default"));
        Ok(())
    }
}
