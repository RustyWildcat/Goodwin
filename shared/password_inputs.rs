pub(crate) fn valid_password_length(password: &str) -> bool {
    (8..=256).contains(&password.chars().take(257).count())
}

pub(crate) fn random_bytes<const N: usize>() -> goodwin_error::Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes)
        .map_err(|_| goodwin_error::report!("Could not generate random bytes"))?;
    Ok(bytes)
}
