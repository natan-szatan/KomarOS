use uuid::Uuid;

/// Prefixed identifiers keep logs and API payloads self-describing.
/// `session_...`, `job_...`, `agent_...`, `msg_...`.
pub fn new_id(prefix: &str) -> String {
    let raw = Uuid::new_v4().simple().to_string();
    format!("{prefix}_{}", &raw[..24])
}

pub fn new_session_id() -> String {
    new_id("ses")
}

pub fn new_job_id() -> String {
    new_id("job")
}

pub fn new_message_id() -> String {
    new_id("msg")
}

pub fn new_agent_id() -> String {
    new_id("agt")
}

pub fn new_file_id() -> String {
    new_id("file")
}

/// Validate an identifier produced by `new_id` for a given prefix.
pub fn check_id(prefix: &str, id: &str) -> bool {
    let Some(rest) = id.strip_prefix(prefix).and_then(|r| r.strip_prefix('_')) else {
        return false;
    };
    rest.len() == 24 && rest.chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_prefixed_and_unique() {
        let a = new_session_id();
        let b = new_session_id();
        assert_ne!(a, b);
        assert!(a.starts_with("ses_"));
        assert!(check_id("ses", &a));
        assert!(!check_id("job", &a));
    }
}
