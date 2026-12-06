use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash as PhcHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use laravel::hash::PasswordHash;

const DUMMY_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHQxMjM0NTY3OA$RdescudvJCsgt3ub+b+dWRWJTmaaJObG";

pub async fn hash(plain: &str) -> laravel::Result<PasswordHash> {
    let input = plain.to_owned();
    let encoded = tokio::task::spawn_blocking(move || {
        Argon2::default()
            .hash_password(input.as_bytes())
            .map(|h| h.to_string())
            .map_err(|err| laravel::Error::msg(format!("password hashing failed: {err}")))
    })
    .await
    .map_err(|err| laravel::Error::msg(format!("password hashing task failed: {err}")))??;

    Ok(PasswordHash::from(encoded))
}

pub async fn verify(plain: &str, stored: &PasswordHash) -> bool {
    let input = plain.to_owned();
    let hash_str = stored.as_str().to_owned();

    tokio::task::spawn_blocking(move || {
        let Ok(parsed) = PhcHash::new(&hash_str) else {
            return false;
        };
        Argon2::default().verify_password(input.as_bytes(), &parsed).is_ok()
    })
    .await
    .unwrap_or(false)
}

pub async fn verify_dummy(plain: &str) {
    let input = plain.to_owned();
    let _ = tokio::task::spawn_blocking(move || {
        if let Ok(parsed) = PhcHash::new(DUMMY_HASH) {
            let _ = Argon2::default().verify_password(input.as_bytes(), &parsed);
        }
    })
    .await;
}
