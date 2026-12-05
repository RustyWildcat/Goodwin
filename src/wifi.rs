use goodwin_error::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
pub(crate) struct WifiCredentials {
    pub ssid: String,
    pub password: String,
}

impl WifiCredentials {
    #[cfg(not(target_os = "espidf"))]
    pub fn psk(&self) -> String {
        use ring::pbkdf2;
        if self.password.len() == 64 {
            return self.password.clone();
        }
        let mut key = [0; 32];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA1,
            std::num::NonZeroU32::new(4096).unwrap(),
            self.ssid.as_bytes(),
            self.password.as_bytes(),
            &mut key,
        );
        crate::checksum::hex(&key)
    }

    pub fn validate(self) -> Result<Self> {
        ensure!(
            (1..=32).contains(&self.ssid.len()) && !self.ssid.chars().any(char::is_control),
            "Invalid Wi-Fi network name"
        );
        let valid_password = match self.password.len() {
            0 => true,
            8..=63 => !self.password.chars().any(char::is_control),
            64 => self.password.bytes().all(|byte| byte.is_ascii_hexdigit()),
            _ => false,
        };
        ensure!(valid_password, "Invalid Wi-Fi password");
        Ok(self)
    }
}
