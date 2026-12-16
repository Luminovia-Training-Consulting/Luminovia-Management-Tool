//! Scope dependent objects by their catalogue and OID. Resolve ownership only
//! after all catalogues have been loaded, regardless of scan order.
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Relation {
    Application,
    View,
    Auth,
    Storage,
}

#[derive(Default)]
pub(super) struct Sources {
    relations: HashMap<i64, Relation>,
    routines: HashSet<i64>,
    types: HashSet<i64>,
    constraints: HashMap<i64, (i64, i64)>,
    triggers: HashMap<i64, (i64, i64)>,
    policies: HashMap<i64, (i64, bool)>,
    defaults: HashMap<i64, i64>,
    returns: HashMap<i64, i64>,
}

fn catalogue(name: &str) -> &str {
    name.strip_prefix("pg_catalog.").unwrap_or(name)
}

impl Sources {
    pub(super) fn relation(&mut self, oid: i64, schema: &str, name: &str, kind: &str) {
        if !super::in_scope(schema, name, kind) {
            return;
        }
        let relation = match schema {
            "storage" => Relation::Storage,
            "auth" => Relation::Auth,
            _ if matches!(kind, "v" | "m") => Relation::View,
            _ => Relation::Application,
        };
        self.relations.insert(oid, relation);
    }

    pub(super) fn routine(&mut self, oid: i64) {
        self.routines.insert(oid);
    }
    pub(super) fn app_type(&mut self, oid: i64) {
        self.types.insert(oid);
    }
    pub(super) fn constraint(&mut self, oid: i64, rel: i64, ty: i64) {
        self.constraints.insert(oid, (rel, ty));
    }
    pub(super) fn trigger(
        &mut self,
        oid: i64,
        rel: i64,
        routine: i64,
        internal: bool,
        constraint: i64,
    ) {
        if !(internal && constraint != 0) {
            self.triggers.insert(oid, (rel, routine));
        }
    }
    pub(super) fn policy(&mut self, oid: i64, rel: i64, name: &str) {
        self.policies
            .insert(oid, (rel, name.starts_with("portal_")));
    }
    pub(super) fn default_expr(&mut self, oid: i64, rel: i64) {
        self.defaults.insert(oid, rel);
    }
    pub(super) fn rule(&mut self, oid: i64, rel: i64, name: &str) {
        if name == "_RETURN" {
            self.returns.insert(oid, rel);
        }
    }

    fn app_relation(&self, oid: i64) -> bool {
        matches!(
            self.relations.get(&oid),
            Some(Relation::Application | Relation::View)
        )
    }

    /// Keep column addresses. Only a view query's own relation-level backlink
    /// disappears. Other self references and out-of-scope targets are valid.
    pub(super) fn resolve(
        &self,
        class: &str,
        oid: i64,
        sub: i32,
        reference: (&str, i64, i32),
    ) -> Option<(&'static str, &'static str, i64, i32)> {
        let direct = match catalogue(class) {
            "pg_class" if self.app_relation(oid) => "pg_class",
            "pg_proc" if self.routines.contains(&oid) => "pg_proc",
            "pg_type" if self.types.contains(&oid) => "pg_type",
            "pg_constraint" => {
                let &(rel, ty) = self.constraints.get(&oid)?;
                if !self.app_relation(rel) && !self.types.contains(&ty) {
                    return None;
                }
                "pg_constraint"
            }
            "pg_trigger" => {
                let &(rel, routine) = self.triggers.get(&oid)?;
                if matches!(
                    self.relations.get(&rel)?,
                    Relation::Auth | Relation::Storage
                ) && !self.routines.contains(&routine)
                {
                    return None;
                }
                "pg_trigger"
            }
            "pg_policy" => {
                let &(rel, portal) = self.policies.get(&oid)?;
                match self.relations.get(&rel)? {
                    Relation::Application | Relation::View => (),
                    Relation::Storage if portal => (),
                    _ => return None,
                }
                "pg_policy"
            }
            "pg_attrdef" => {
                return self.app_relation(*self.defaults.get(&oid)?).then_some((
                    "column_definition",
                    "pg_attrdef",
                    oid,
                    sub,
                ));
            }
            "pg_rewrite" => {
                let &view = self.returns.get(&oid)?;
                if self.relations.get(&view) != Some(&Relation::View)
                    || (catalogue(reference.0) == "pg_class"
                        && reference.1 == view
                        && reference.2 == 0)
                {
                    return None;
                }
                return Some(("view_query", "pg_class", view, 0));
            }
            _ => return None,
        };
        Some(("direct", direct, oid, sub))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const TARGET: (&str, i64, i32) = ("pg_namespace", 999, 0);
    #[test]
    fn class_namespaces_and_subobjects_are_distinct() {
        let mut sources = Sources::default();
        for (oid, kind) in ["r", "p", "v", "m", "f", "S", "i", "s", "t"]
            .into_iter()
            .enumerate()
        {
            let id = oid as i64 + 1;
            sources.relation(id, "public", "sample", kind);
            assert_eq!(
                sources.resolve("pg_class", id, 7, TARGET),
                (id <= 6).then_some(("direct", "pg_class", id, 7))
            );
        }
        assert_eq!(sources.resolve("pg_proc", 1, 0, TARGET), None);
        sources.routine(1);
        sources.app_type(1);
        for class in ["pg_proc", "pg_type", "pg_class"] {
            assert_eq!(
                sources.resolve(class, 1, 0, (class, 1, 0)),
                Some(("direct", class, 1, 0))
            );
        }
        assert_eq!(sources.resolve("other.pg_class", 1, 0, TARGET), None);
    }
    #[test]
    fn boundary_objects_need_qualified_owners() {
        assert!(crate::BOUNDARY.windows(2).all(|pair| pair[0] < pair[1]));
        let mut s = Sources::default();
        for (id, name) in crate::BOUNDARY
            .into_iter()
            .chain([
                "auth.sessions",
                "storage.versions",
                "other.objects",
                "private.jobs",
            ])
            .enumerate()
        {
            let id = id as i64 + 1;
            let (schema, table) = name.split_once('.').unwrap();
            s.trigger(id, id, 11, false, 17);
            s.policy(id, id, "portal_read");
            s.relation(id, schema, table, "r");
        }
        s.routine(11);
        for id in 1..=8 {
            assert_eq!(s.resolve("pg_class", id, 0, TARGET).is_some(), id == 8);
            assert_eq!(
                s.resolve("pg_policy", id, 0, TARGET).is_some(),
                matches!(id, 3 | 4 | 8)
            );
            assert_eq!(
                s.resolve("pg_trigger", id, 0, TARGET).is_some(),
                matches!(id, 1..=4 | 8)
            );
        }
        s.trigger(20, 1, 12, false, 0);
        s.trigger(21, 8, 12, true, 1);
        s.trigger(22, 8, 12, true, 0);
        s.policy(20, 3, "portalXread");
        s.policy(21, 8, "other");
        assert!(s.resolve("pg_trigger", 20, 0, TARGET).is_none());
        assert!(s.resolve("pg_trigger", 21, 0, TARGET).is_none());
        assert!(s.resolve("pg_trigger", 22, 0, TARGET).is_some());
        assert!(s.resolve("pg_policy", 20, 0, TARGET).is_none());
        assert!(s.resolve("pg_policy", 21, 0, TARGET).is_some());
    }
    #[test]
    fn constraints_follow_relation_or_type_and_defaults_require_application_relation() {
        let mut s = Sources::default();
        s.constraint(1, 10, 0);
        s.constraint(2, 0, 11);
        s.constraint(3, 12, 0);
        s.default_expr(1, 10);
        s.default_expr(2, 12);
        s.relation(10, "private", "jobs", "p");
        s.app_type(11);
        s.relation(12, "auth", "users", "r");
        for oid in [1, 2] {
            assert!(s.resolve("pg_constraint", oid, 0, TARGET).is_some());
        }
        assert!(s.resolve("pg_constraint", 3, 0, TARGET).is_none());
        assert_eq!(
            s.resolve("pg_attrdef", 1, 2, TARGET),
            Some(("column_definition", "pg_attrdef", 1, 2))
        );
        assert!(s.resolve("pg_attrdef", 2, 0, TARGET).is_none());
    }
    #[test]
    fn only_relation_level_view_backlinks_are_suppressed() {
        for kind in ["v", "m"] {
            let mut s = Sources::default();
            s.relation(7, "public", "report", kind);
            s.relation(8, "private", "jobs", "r");
            s.rule(1, 7, "_RETURN");
            s.rule(2, 7, "custom");
            s.rule(3, 8, "_RETURN");
            assert!(
                s.resolve("pg_rewrite", 1, 0, ("pg_catalog.pg_class", 7, 0))
                    .is_none()
            );
            for target in [
                ("pg_class", 7, 1),
                ("pg_class", 8, 0),
                ("pg_proc", 7, 0),
                TARGET,
            ] {
                assert_eq!(
                    s.resolve("pg_rewrite", 1, 5, target),
                    Some(("view_query", "pg_class", 7, 0))
                );
            }
            for oid in [2, 3] {
                assert!(s.resolve("pg_rewrite", oid, 0, TARGET).is_none());
            }
        }
    }
}
