use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Ordered access level. Higher levels include everything the lower ones allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum AccessLevel {
    /// Can only read state: models, logs, maps, file contents.
    ReadOnly = 0,
    /// Normal interactive use: chat, own files, read-only tools.
    User = 1,
    /// System changes: install packages, restart services, edit configs.
    Admin = 2,
    /// Destructive or privileged operations: disk writes, raw sockets, root tooling.
    Root = 3,
}

impl AccessLevel {
    pub fn allows(self, required: AccessLevel) -> bool {
        self >= required
    }

    pub fn as_str(self) -> &'static str {
        match self {
            AccessLevel::ReadOnly => "READ_ONLY",
            AccessLevel::User => "USER",
            AccessLevel::Admin => "ADMIN",
            AccessLevel::Root => "ROOT",
        }
    }

    /// Operations at this level always require an explicit confirmation token,
    /// even when the caller holds the level.
    pub fn needs_confirmation(self) -> bool {
        self >= AccessLevel::Admin
    }
}

impl fmt::Display for AccessLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for AccessLevel {
    type Err = crate::KomarError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_uppercase().as_str() {
            "READ_ONLY" | "READONLY" | "READ" => Ok(AccessLevel::ReadOnly),
            "USER" => Ok(AccessLevel::User),
            "ADMIN" => Ok(AccessLevel::Admin),
            "ROOT" | "SYSTEM" => Ok(AccessLevel::Root),
            other => Err(crate::KomarError::BadRequest(format!(
                "unknown access level: {other}"
            ))),
        }
    }
}

/// A grant of a level to a principal (user id or API token label).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Grant {
    pub principal: String,
    pub level: AccessLevel,
}

/// The decision returned by the policy engine for one requested action.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Decision {
    pub allowed: bool,
    pub level: AccessLevel,
    pub requires_confirmation: bool,
    pub reason: String,
}

/// Evaluate whether `holder` may perform an action that needs `required`.
pub fn check(holder: AccessLevel, required: AccessLevel) -> Decision {
    let allowed = holder.allows(required);
    Decision {
        allowed,
        level: required,
        requires_confirmation: allowed && required.needs_confirmation(),
        reason: if allowed {
            format!("{holder} satisfies {required}")
        } else {
            format!("{holder} does not satisfy {required}")
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordering_is_total() {
        assert!(AccessLevel::Root > AccessLevel::Admin);
        assert!(AccessLevel::Admin > AccessLevel::User);
        assert!(AccessLevel::User > AccessLevel::ReadOnly);
    }

    #[test]
    fn user_cannot_run_root_tool() {
        let d = check(AccessLevel::User, AccessLevel::Root);
        assert!(!d.allowed);
        assert!(!d.requires_confirmation);
    }

    #[test]
    fn admin_action_needs_confirmation() {
        let d = check(AccessLevel::Admin, AccessLevel::Admin);
        assert!(d.allowed);
        assert!(d.requires_confirmation);
    }

    #[test]
    fn parse_aliases() {
        assert_eq!(
            "readonly".parse::<AccessLevel>().unwrap(),
            AccessLevel::ReadOnly
        );
        assert_eq!("ROOT".parse::<AccessLevel>().unwrap(), AccessLevel::Root);
        assert!("chef".parse::<AccessLevel>().is_err());
    }
}
