use super::*;
use crate::invoice_repository::learning_notices::Notice;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    p_run_id: String,
    p_action: String,
    p_payload: Value,
    p_expected_policy: i32,
}
fn keys(data: &Value, allowed: &[&str]) -> Result<()> {
    if data
        .as_object()
        .is_none_or(|obj| obj.keys().any(|key| !allowed.contains(&key.as_str())))
    {
        return Err(BAD);
    }
    Ok(())
}
fn string<'a>(data: &'a Value, key: &str) -> Result<&'a str> {
    data[key].as_str().ok_or(BAD)
}
fn numeric(data: &Value, key: &str) -> Result<i32> {
    data[key]
        .as_i64()
        .filter(|x| (0..=999999999).contains(x))
        .map(|x| x as i32)
        .ok_or(BAD)
}
fn reason(data: &Value, min: usize) -> Result<&str> {
    let explanation = string(data, "reason")?.trim_matches(' ');
    if !(min..=500).contains(&explanation.chars().count()) {
        return Err(BAD);
    }
    Ok(explanation)
}
fn categories(values: &Value) -> Result<HashMap<&str, u8>> {
    let list = values.as_array().ok_or(BAD)?;
    if list.len() > 15 {
        return Err(BAD);
    }
    let mut levels = HashMap::new();
    for category in list {
        keys(category, &["id", "parent_id", "label"])?;
        let key = string(category, "id")?;
        if id(key)? != key
            || key.as_bytes().get(14) != Some(&b'4')
            || !matches!(
                key.as_bytes().get(19).copied(),
                Some(b'8' | b'9' | b'a' | b'b')
            )
            || !(1..=80).contains(&string(category, "label")?.trim_matches(' ').chars().count())
        {
            return Err(BAD);
        }
        let depth = if category["parent_id"].is_null() {
            1
        } else {
            *levels.get(string(category, "parent_id")?).ok_or(BAD)? + 1
        };
        if depth > 3 || levels.insert(key, depth).is_some() {
            return Err(BAD);
        }
    }
    Ok(levels)
}
async fn policy(db: &mut PgConnection, ctx: &Context, data: &Value, revision: i32) -> Result<i32> {
    keys(
        data,
        &[
            "items",
            "categories",
            "threshold",
            "separate_reviewer",
            "missing_required",
        ],
    )?;
    let groups = data.get("categories").cloned().unwrap_or_else(|| json!([]));
    let known = categories(&groups)?;
    let threshold = numeric(data, "threshold")?;
    let missing = string(data, "missing_required")?;
    let separate = data["separate_reviewer"].as_bool().ok_or(BAD)?;
    let mut items = data["items"].as_array().ok_or(BAD)?.clone();
    if threshold > 100 || !matches!(missing, "block" | "zero") || !(1..=30).contains(&items.len()) {
        return Err(BAD);
    }
    let labels = weighted::sources(db).await?;
    let mut seen = HashSet::new();
    let (mut base, mut bonus) = (0, 0);
    for item in &mut items {
        keys(item, &["key", "weight", "treatment", "category_id"])?;
        let key = string(item, "key")?;
        if !seen.insert(key.to_owned())
            || (!item["category_id"].is_null() && !known.contains_key(string(item, "category_id")?))
        {
            return Err(BAD);
        }
        let weight = numeric(item, "weight")?;
        if !(1..=100).contains(&weight) {
            return Err(BAD);
        }
        match string(item, "treatment")? {
            "required" | "optional" => base += weight,
            "bonus" => bonus += weight,
            _ => return Err(BAD),
        }
        let label = labels
            .iter()
            .find(|source| source["key"] == key)
            .ok_or(BAD)?;
        item["label"] = label["label"].clone();
    }
    if base != 100 || bonus > 100 {
        return Err(BAD);
    }
    let next = revision.checked_add(1).ok_or(STALE)?;
    sqlx::query("insert into private.grading_write_policy(run_id,version,threshold,missing_required,separate_reviewer,items,created_by,categories)
 values($1::text::uuid,$2,$3,$4,$5,$6::text::jsonb,auth.uid(),$7::text::jsonb)")
 .bind(&ctx.run).bind(next).bind(threshold).bind(missing).bind(separate).bind(Value::Array(items).to_string()).bind(groups.to_string()).execute(db).await?;
    Ok(next)
}
async fn lock(db: &mut PgConnection, ctx: &Context) -> Result<()> {
    if !ctx.manage {
        return Err(DENIED);
    }
    if !ctx.internal {
        sqlx::query("select singleton from private.path_lock_identity for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.path_skill_course for no key update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if ctx.internal {
        sqlx::query("select singleton from private.path_lock_platform for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select id from private.path_skill_org for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select organisation_id from private.path_skill_premium for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.path_lock_profile where id=auth.uid() for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select user_id from private.path_lock_role where user_id=auth.uid() order by role for share").fetch_all(&mut *db).await?;
    sqlx::query("select id from private.paths_skills where writable and assessor")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
struct Change<'a> {
    run: &'a str,
    user: &'a str,
    data: &'a Value,
    policy: &'a Value,
    version: i32,
}
impl Change<'_> {
    async fn exempt(&self, db: &mut PgConnection) -> Result<i32> {
        let data = self.data;
        keys(
            data,
            &["user_id", "key", "excused", "reason", "expected_exemption"],
        )?;
        let key = string(data, "key")?;
        let excused = data["excused"].as_bool().ok_or(BAD)?;
        let note = reason(data, 3)?;
        let expected = numeric(data, "expected_exemption")?;
        if !array(&self.policy["items"])?
            .iter()
            .any(|s| s["key"] == key)
        {
            return Err(BAD);
        }
        let existing = weighted::exemptions(db, self.version).await?;
        if existing[key]["revision"].as_i64().unwrap_or(0) != i64::from(expected) {
            return Err(STALE);
        }
        let next = expected.checked_add(1).ok_or(STALE)?;
        sqlx::query("insert into private.grading_write_exemption(run_id,user_id,policy_version,item_key,revision,excused,reason,created_by)
 values($1::text::uuid,$2::text::uuid,$3,$4,$5,$6,$7,auth.uid())")
 .bind(self.run).bind(self.user).bind(self.version).bind(key).bind(next).bind(excused).bind(note).execute(db).await?;
        Ok(next)
    }
    async fn result(&self, db: &mut PgConnection, review: bool) -> Result<i32> {
        let data = self.data;
        let expected = numeric(data, "expected_review")?;
        let released = numeric(data, "expected_release")?;
        let draft = weighted::draft(db).await?;
        if draft["revision"].as_i64().unwrap_or(0) != i64::from(expected)
            || weighted::latest(db).await? != released
        {
            return Err(STALE);
        }
        // Both operations re-read the input evidence under the course lock. The
        // submitted fingerprint is only a compare-and-swap token.
        let exemptions = weighted::exemptions(db, self.version).await?;
        let result = snapshot::calculate(db, self.policy, &exemptions).await?;
        if result.preview["percent"].is_null() {
            return Err(STALE);
        }
        if review {
            keys(
                data,
                &[
                    "user_id",
                    "expected_review",
                    "expected_release",
                    "fingerprint",
                    "reason",
                ],
            )?;
            let explanation = reason(data, if released > 0 { 3 } else { 0 })?;
            if data["fingerprint"] != result.fingerprint {
                return Err(STALE);
            }
            let next = expected.checked_add(1).ok_or(STALE)?;
            sqlx::query("insert into private.grading_write_review(run_id,user_id,revision,policy_version,prior_release,fingerprint,snapshot,reason,reviewed_by)
 values($1::text::uuid,$2::text::uuid,$3,$4,$5,$6,$7::text::jsonb,$8,auth.uid())")
 .bind(self.run).bind(self.user).bind(next).bind(self.version).bind(released).bind(result.fingerprint).bind(result.body).bind(explanation).execute(db).await?;
            Ok(next)
        } else {
            keys(data, &["user_id", "expected_review", "expected_release"])?;
            if expected == 0
                || draft["prior_release"] != released
                || draft["policy_version"] != self.version
                || draft["fingerprint"] != result.fingerprint
            {
                return Err(STALE);
            }
            if self.policy["separate_reviewer"] == true && draft["own_review"] == true {
                return Err(DENIED);
            }
            let next = released.checked_add(1).ok_or(STALE)?;
            let notice = Notice::Weighted {
                learner: self.user,
                revision: next,
            };
            notice.arm(db, self.run).await?;
            sqlx::query("insert into private.grading_write_release(run_id,user_id,revision,review_revision,released_by)
 values($1::text::uuid,$2::text::uuid,$3,$4,auth.uid())")
 .bind(self.run).bind(self.user).bind(next).bind(expected).execute(&mut *db).await?;
            notice.emit(db, self.run).await?;
            Ok(next)
        }
    }
}
pub(super) async fn execute(db: &mut PgConnection, q: Request) -> Result<Value> {
    let action = q.p_action.as_str();
    let version = q.p_expected_policy;
    let data = &q.p_payload;
    if version < 0
        || !matches!(action, "policy" | "exempt" | "review" | "release")
        || !data.is_object()
    {
        return Err(BAD);
    }
    let ctx = Context::load(db, &q.p_run_id).await?;
    lock(db, &ctx).await?;
    let current = weighted::policy(db).await?;
    if current["version"].as_i64().unwrap_or(0) != i64::from(version) {
        return Err(STALE);
    }
    let (event, details, next) = if action == "policy" {
        let next = policy(db, &ctx, data, version).await?;
        (
            "course.weighted_policy_saved".to_owned(),
            json!({"version":next}),
            next,
        )
    } else {
        if current.is_null() {
            return Err(BAD);
        }
        let user = id(string(data, "user_id")?)?;
        if user == ctx.actor {
            return Err(DENIED);
        }
        ctx.subject(db, &user).await?;
        sqlx::query("select user_id from private.grading_write_enrolment for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        let change = Change {
            run: &ctx.run,
            user: &user,
            data,
            policy: &current,
            version,
        };
        let next = if action == "exempt" {
            change.exempt(db).await?
        } else {
            change.result(db, action == "review").await?
        };
        (
            format!("course.weighted_grade_{action}"),
            json!({"user_id":user,"version":next,"policy_version":version}),
            next,
        )
    };
    sqlx::query(crate::admin_activity::GRADING_WRITE_AUDIT)
        .bind(event)
        .bind(&ctx.run)
        .bind(details.to_string())
        .execute(db)
        .await?;
    Ok(json!({"version":next}))
}
