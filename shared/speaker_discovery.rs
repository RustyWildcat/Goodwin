pub const SERVICE_TYPE: &str = "_goodwin._tcp.local.";

pub fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn hostname(id: &str) -> String {
    format!("goodwin-{id}")
}
