//! Pure counterpart of private.normalise_account_api_scopes in migration
//! 20261210180100. A normalised set describes input only. PostgreSQL retains
//! current actor and target checks, locks, expected-scope comparisons, grants,
//! credential issuance and revocation, and audit writes.

use std::fmt;

const READ: &str = "planning.read";
const WRITE: &str = "planning.write";

/// The adapter must preserve SQL NULL, array rank and nullable elements.
/// PostgreSQL reports no rank for an empty array. A non-default lower bound
/// on a one-dimensional array is immaterial because SQL rebuilds the result.
#[derive(Clone, Copy)]
pub enum ScopeArray<'a> {
    Null,
    Empty,
    OneDimensional(&'a [Option<&'a str>]),
    Multidimensional,
}

/// The four distinct input sets. Write does not implicitly include read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccountApiScopes {
    Empty,
    Read,
    Write,
    ReadWrite,
}

impl AccountApiScopes {
    /// Return the SQL helper's canonical ordering without retaining input text.
    pub const fn names(self) -> &'static [&'static str] {
        match self {
            Self::Empty => &[],
            Self::Read => &[READ],
            Self::Write => &[WRITE],
            Self::ReadWrite => &[READ, WRITE],
        }
    }
}

/// All invalid inputs map to PostgreSQL invalid_parameter_value. Never echo
/// unknown caller-supplied values in an error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidScopes;

impl InvalidScopes {
    pub const SQLSTATE: &'static str = "22023";
}

impl fmt::Display for InvalidScopes {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid_parameter_value")
    }
}

impl std::error::Error for InvalidScopes {}

/// Match exactly the valid text arrays, rejecting duplicates before any
/// deduplication, trimming or case conversion could change the request.
///
/// set_account_api_access accepts an empty set and skips this helper for a
/// NULL expected value. issue_account_api_token separately rejects an empty
/// result. Neither caller's policy is part of this shared normalisation.
pub fn normalise_account_api_scopes(
    input: ScopeArray<'_>,
) -> Result<AccountApiScopes, InvalidScopes> {
    use AccountApiScopes::{Empty, Read, ReadWrite, Write};
    match input {
        ScopeArray::Null | ScopeArray::Multidimensional => Err(InvalidScopes),
        ScopeArray::Empty | ScopeArray::OneDimensional([]) => Ok(Empty),
        ScopeArray::OneDimensional([Some(READ)]) => Ok(Read),
        ScopeArray::OneDimensional([Some(WRITE)]) => Ok(Write),
        ScopeArray::OneDimensional([Some(READ), Some(WRITE)] | [Some(WRITE), Some(READ)]) => {
            Ok(ReadWrite)
        }
        ScopeArray::OneDimensional(_) => Err(InvalidScopes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SQL NULL is distinct from an empty set, including the no-rank empty
    /// representation. A multidimensional array must never be flattened.
    #[test]
    fn distinguishes_null_empty_and_multidimensional_arrays() {
        for input in [ScopeArray::Null, ScopeArray::Multidimensional] {
            assert_eq!(normalise_account_api_scopes(input), Err(InvalidScopes));
        }
        for input in [ScopeArray::Empty, ScopeArray::OneDimensional(&[])] {
            let result = normalise_account_api_scopes(input).unwrap();
            assert_eq!(result, AccountApiScopes::Empty);
            assert!(result.names().is_empty());
        }
        assert_eq!(InvalidScopes::SQLSTATE, "22023");
    }

    /// Exercise every nonempty valid ordering, including write by itself.
    #[test]
    fn returns_distinct_scopes_in_read_then_write_order() {
        let read = Some("planning.read");
        let write = Some("planning.write");
        let normalise = |values: &[Option<&str>]| {
            normalise_account_api_scopes(ScopeArray::OneDimensional(values)).unwrap()
        };
        assert_eq!(normalise(&[read]).names(), ["planning.read"]);
        assert_eq!(normalise(&[write]).names(), ["planning.write"]);
        for pair in [[read, write], [write, read]] {
            let result = normalise(&pair);
            assert_eq!(result, AccountApiScopes::ReadWrite);
            assert_eq!(result.names(), ["planning.read", "planning.write"]);
        }
    }

    /// A valid element must not rescue a duplicate, a NULL or an extra entry.
    #[test]
    fn rejects_duplicates_null_elements_and_excess_cardinality() {
        let read = Some("planning.read");
        let write = Some("planning.write");
        for values in [
            &[None][..],
            &[None, read],
            &[write, None],
            &[None, None],
            &[read, read],
            &[write, write],
            &[read, write, read],
        ] {
            assert_eq!(
                normalise_account_api_scopes(ScopeArray::OneDimensional(values)),
                Err(InvalidScopes)
            );
        }
    }

    /// The allowlist is exact even in a two-element array.
    #[test]
    fn rejects_unknown_case_changed_and_padded_names() {
        for name in [
            "",
            "planning",
            "planning.admin",
            "Planning.read",
            "planning.WRITE",
            " planning.read",
            "planning.write ",
            "planning.read\n",
            "planning.ｒead",
        ] {
            let unknown = Some(name);
            for values in [
                &[unknown][..],
                &[unknown, Some(WRITE)],
                &[Some(READ), unknown],
            ] {
                assert_eq!(
                    normalise_account_api_scopes(ScopeArray::OneDimensional(values)),
                    Err(InvalidScopes)
                );
            }
        }
    }
}
