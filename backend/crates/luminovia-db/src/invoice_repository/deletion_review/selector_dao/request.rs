//! Request ownership is recorded either in the result or in the original
//! payload. Preserve the digest notation, but bind each field's keys once.
use super::super::{LIMIT, ReadError, Result, key_filter};
use sea_query::{
    Expr, ExprTrait,
    extension::postgres::{PgExpr, PgFunc},
};

#[derive(Clone, Copy)]
pub(in crate::invoice_repository::deletion_review) enum Owner {
    Job,
    Claim,
}

impl Owner {
    fn field(self) -> &'static str {
        match self {
            Self::Job => "job_id",
            Self::Claim => "claim_id",
        }
    }

    pub(in crate::invoice_repository::deletion_review) fn fingerprint(self, id: &str) -> String {
        format!(
            "x.result='{id}'::uuid or x.payload->>'{}'='{id}'",
            self.field()
        )
    }
}

pub(in crate::invoice_repository::deletion_review) fn replacements(ids: &[String]) -> String {
    let ids = ids.join(",");
    format!(
        "x.result->>'id'=any('{{{ids}}}'::text[]) or x.payload->>'offer'=any('{{{ids}}}'::text[])"
    )
}

#[derive(Default)]
struct Requests {
    jobs: Vec<String>,
    claims: Vec<String>,
    offers: Option<Vec<String>>,
}

impl Requests {
    fn add(&mut self, result: &str, payload: &str) -> Result<bool> {
        if let Some(id) = result
            .strip_prefix("result='")
            .and_then(|s| s.strip_suffix("'::uuid"))
        {
            if self.offers.is_some() || id.len() != 36 {
                return Ok(false);
            }
            let Some((field, value)) = payload
                .strip_prefix("payload->>'")
                .and_then(|s| s.split_once("'='"))
            else {
                return Ok(false);
            };
            if value.strip_suffix("'") != Some(id) {
                return Ok(false);
            }
            let keys = match field {
                "job_id" => &mut self.jobs,
                "claim_id" => &mut self.claims,
                _ => return Ok(false),
            };
            super::super::parse_uuid_bytes(id).map_err(|_| super::super::BAD)?;
            // JSON string comparisons are case sensitive.
            keys.push(id.to_owned());
            return Ok(true);
        }
        let Some(ids) = result
            .strip_prefix("result->>'id'=any('{")
            .and_then(|s| s.strip_suffix("}'::text[])"))
        else {
            return Ok(false);
        };
        if !self.jobs.is_empty()
            || !self.claims.is_empty()
            || payload
                .strip_prefix("payload->>'offer'=any('{")
                .and_then(|s| s.strip_suffix("}'::text[])"))
                != Some(ids)
        {
            return Ok(false);
        }
        self.offers
            .get_or_insert_with(Vec::new)
            .extend(key_filter::uuid_values(ids)?);
        Ok(true)
    }

    fn condition(self, alias: &'static str) -> Expr {
        let text_matches = |column: &'static str, field: &'static str, values: Vec<String>| {
            Expr::col((alias, column))
                .cast_json_field(Expr::Constant(field.into()))
                .eq(PgFunc::any(Expr::val(values).cast_as("text[]")))
        };
        if let Some(offers) = self.offers {
            return text_matches("result", "id", offers.clone())
                .or(text_matches("payload", "offer", offers));
        }
        let ids = self
            .jobs
            .iter()
            .chain(&self.claims)
            .cloned()
            .collect::<Vec<_>>();
        let mut filter = Expr::col((alias, "result")).eq(PgFunc::any(
            Expr::val(ids).cast_as("text[]").cast_as("uuid[]"),
        ));
        for (owner, keys) in [(Owner::Job, self.jobs), (Owner::Claim, self.claims)] {
            if !keys.is_empty() {
                filter = filter.or(text_matches("payload", owner.field(), keys));
            }
        }
        filter
    }
}

// Scope merging adds parentheses around complete pairs. Only ORs of complete
// pairs can be combined. Never move a condition across a permission guard.
pub(super) fn lower(input: &str) -> Result<Option<Expr>> {
    let mut arms = input.split(" or ");
    let mut depth = 0;
    let mut source = None;
    let mut requests = Requests::default();
    let mut count = 0;
    while let Some(left) = arms.next() {
        let body = left.trim_start_matches('(');
        depth += left.len() - body.len();
        let Some((alias, result)) = body.split_once('.') else {
            return Ok(None);
        };
        let alias = match alias {
            "x" => "x",
            "y" => "y",
            _ => return Ok(None),
        };
        if source.is_some_and(|s| s != alias) || !result.starts_with("result") {
            return Ok(None);
        }
        source = Some(alias);
        let Some(second) = arms
            .next()
            .and_then(|s| s.strip_prefix(alias))
            .and_then(|s| s.strip_prefix('.'))
        else {
            return Ok(None);
        };
        let trimmed = second.trim_end_matches(')');
        let end = trimmed.len() + usize::from(second.starts_with("payload->>'offer'=any("));
        let Some(payload) = second.get(..end) else {
            return Ok(None);
        };
        let Some(next) = depth.checked_sub(second.len() - end) else {
            return Ok(None);
        };
        depth = next;
        if !requests.add(result, payload)? {
            return Ok(None);
        }
        count += 1;
        if count > LIMIT / 2 {
            return Err(ReadError::TooLarge);
        }
    }
    if depth != 0 {
        return Ok(None);
    }
    Ok(source.map(|alias| requests.condition(alias)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invoice_repository::builder::statement;
    use sea_query::Query;

    #[test]
    fn merged_requests_keep_field_identity_and_bound_size() {
        let id = "00000000-0000-4000-8000-000000000033";
        let job = Owner::Job.fingerprint(id);
        let claim = Owner::Claim.fingerprint(id);
        let combined = format!("(({job}) or ({claim}))");
        let input = vec![combined; 1024].join(" or ");
        let (sql, args) = statement(Query::select().expr(lower(&input).unwrap().unwrap()));
        assert_eq!(args.0.0.len(), 3);
        assert!(!str::contains(&sql.0, id));
        let empty = replacements(&[]);
        assert_eq!(
            empty,
            "x.result->>'id'=any('{}'::text[]) or x.payload->>'offer'=any('{}'::text[])"
        );
        assert!(lower(&empty).unwrap().is_some());
        for mixed in [
            job.replacen("x.", "y.", 1),
            job.replace("job_id", "account_id"),
            job.replacen(id, "00000000-0000-4000-8000-000000000034", 1),
            format!("({job}) or ({empty})"),
            format!("({job}) and x.active"),
            format!("({claim}"),
            format!("{empty})"),
        ] {
            assert!(lower(&mixed).unwrap().is_none(), "{mixed}");
        }
    }
}
