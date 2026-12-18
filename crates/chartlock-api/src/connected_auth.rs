//! Local connected demo only. Login keys or an optional shared demo password are stored outside
//! the app. Only digests reach Rust. Neither a role nor a Meko token grants login.
use anyhow::{Result, ensure};
use chartlock_core::{AppConfig, AuthenticatedPrincipal, Role, RuntimeMode, sha256_hex};
use subtle::ConstantTimeEq;

#[derive(Clone)]
pub struct ConnectedAuth {
    digests: [String; 3],
    shared_demo: bool,
}

const ACCOUNTS: [(&str, Role); 3] = [
    ("clinician_1", Role::Clinical),
    ("pharmacist_1", Role::Pharmacy),
    ("billing_1", Role::Billing),
];

fn valid_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|c| c.is_ascii_hexdigit())
}

impl ConnectedAuth {
    pub fn from_env(cfg: &mut AppConfig) -> Result<Self> {
        let addr: std::net::SocketAddr = cfg.api_bind_addr.parse()?;
        ensure!(
            addr.ip().is_loopback()
                && [
                    "http://127.0.0.1:13001",
                    "http://127.0.0.1:3000",
                    "http://localhost:3000"
                ]
                .contains(&cfg.web_origin.as_str()),
            "connected demo is restricted to loopback"
        );
        ensure!(
            valid_hex(&cfg.session_secret),
            "connected session secret must be 32 random bytes encoded as hex"
        );
        let digests = ["CLINICAL", "PHARMACY", "BILLING"].map(|role| {
            std::env::var(format!("CHARTLOCK_{role}_LOGIN_SHA256")).unwrap_or_default()
        });
        let auth = match std::env::var("CHARTLOCK_DEMO_LOGIN_SHA256") {
            Ok(digest) => Self::demo(cfg.mode, digest)?,
            Err(std::env::VarError::NotPresent) => Self::new(digests)?,
            Err(e) => return Err(e.into()),
        };
        // Changing a login key or switching mode invalidates prior cookies.
        cfg.session_secret = chartlock_db::DbRepo::hash_session_token(
            &cfg.session_secret,
            &format!("{}:{}", cfg.mode.as_str(), auth.digests.join(":")),
        );
        Ok(auth)
    }

    fn new(digests: [String; 3]) -> Result<Self> {
        ensure!(
            digests.iter().enumerate().all(|(i, d)| valid_hex(d)
                && d == &d.to_ascii_lowercase()
                && !digests[..i].contains(d)),
            "each connected principal requires a distinct login digest"
        );
        Ok(Self {
            digests,
            shared_demo: false,
        })
    }

    fn demo(mode: RuntimeMode, digest: String) -> Result<Self> {
        ensure!(
            mode == RuntimeMode::Integration
                && valid_hex(&digest)
                && digest == digest.to_ascii_lowercase(),
            "A shared demo password is only supported in local integration mode"
        );
        Ok(Self {
            digests: std::array::from_fn(|_| digest.clone()),
            shared_demo: true,
        })
    }

    pub fn verify(&self, username: &str, key: Option<&str>) -> bool {
        let Some(key) = key.filter(|k| {
            if self.shared_demo {
                !k.trim().is_empty() && k.len() <= 128
            } else {
                valid_hex(k)
            }
        }) else {
            return false;
        };
        let digest = sha256_hex(key.as_bytes());
        ACCOUNTS
            .iter()
            .zip(&self.digests)
            .any(|((name, _), stored)| {
                *name == username && bool::from(stored.as_bytes().ct_eq(digest.as_bytes()))
            })
    }

    pub fn permits(p: &AuthenticatedPrincipal) -> bool {
        ACCOUNTS.contains(&(p.username.as_str(), p.role))
            && p.principal_id == p.username
            && !p.can_compare_sessions
            && (p.role == Role::Clinical || !p.can_approve_disclosure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn demo_password_accepts_only_the_three_demo_accounts() {
        let value = "synthetic-password";
        let digest = sha256_hex(value.as_bytes());
        assert!(ConnectedAuth::demo(RuntimeMode::Live, digest.clone()).is_err());
        assert!(ConnectedAuth::demo(RuntimeMode::Fixture, digest.clone()).is_err());
        assert!(ConnectedAuth::demo(RuntimeMode::Integration, String::new()).is_err());
        let auth = ConnectedAuth::demo(RuntimeMode::Integration, digest).unwrap();
        for (name, _) in ACCOUNTS {
            assert!(auth.verify(name, Some(value)));
            assert!(!auth.verify(name, Some("wrong")));
            assert!(!auth.verify(name, None));
        }
        for name in ["publisher", "demo_comparator", "admin", ""] {
            assert!(!auth.verify(name, Some(value)));
        }
    }

    #[test]
    fn credentials_cannot_be_reused_or_choose_another_role() {
        let keys = ["a", "b", "c"].map(|s| s.repeat(64));
        let ds = keys.each_ref().map(|s| sha256_hex(s.as_bytes()));
        assert!(ConnectedAuth::new([ds[0].clone(), ds[0].clone(), ds[2].clone()]).is_err());
        let a = ConnectedAuth::new(ds).unwrap();
        for (i, (name, _)) in ACCOUNTS.iter().enumerate() {
            assert!(a.verify(name, Some(&keys[i])));
            assert!(!a.verify(name, None));
            assert!(!a.verify(name, Some(&keys[(i + 1) % 3])));
            assert!(!a.verify("demo_comparator", Some(&keys[i])));
        }
    }
}
