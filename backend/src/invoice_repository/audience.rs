//! Evaluate once per publication snapshot, including batch candidate searches.
//! Priority opens to everyone at the cutoff. Selected-only offers close then.
use super::{ReadError, period::stamp};
use jiff::Timestamp;

#[derive(Clone, Copy, Default)]
pub(super) enum Audience {
    #[default]
    Open,
    Closed,
    Invited {
        expires: Option<Timestamp>,
    },
}

impl Audience {
    pub(super) fn at(
        state: Option<&str>,
        mode: Option<&str>,
        until: Option<&str>,
        now: Timestamp,
    ) -> Result<Self, ReadError> {
        if !matches!(state, Some("active" | "expired"))
            || !matches!(mode, Some("selected" | "priority"))
        {
            return Ok(Self::Open);
        }
        let selected = mode == Some("selected");
        let end = match until {
            Some("infinity") => return Ok(Self::Invited { expires: None }),
            None | Some("-infinity") => None,
            Some(raw) => Some(stamp(raw)?),
        };
        Ok(match end {
            Some(t) if t > now => Self::Invited {
                expires: selected.then_some(t),
            },
            _ if selected => Self::Closed,
            _ => Self::Open,
        })
    }

    pub(super) fn allows(self, invited: bool) -> bool {
        match self {
            Self::Open => true,
            Self::Closed => false,
            Self::Invited { .. } => invited,
        }
    }
    // A selected-only admission must still be valid at the protected write.
    pub(super) fn expires(self) -> Option<Timestamp> {
        match self {
            Self::Invited { expires } => expires,
            _ => None,
        }
    }
}
