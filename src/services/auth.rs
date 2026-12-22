use argon2::password_hash::{SaltString, rand_core::OsRng};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash};
use jsonwebtoken::{DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Password hash of the test account that a migration creates
/// (`20260903000000_seed_test_user.sql`). Its password is not a secret.
pub const SEEDED_TEST_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$RQfUmN7QIQTaTDgeHdGl3g$+U4h7xWscx57ik8EO85ndpmkKJxO0joy8AFeiWEeVxU";

#[derive(Serialize, Deserialize)]
pub struct Claims {
    pub sub: String, // user UUID
    pub exp: usize,  // unix timestamp
}

pub fn hash_password(password: &str) -> anyhow::Result<String, password_hash::Error> {
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    Ok(argon2
        .hash_password(password.as_bytes(), &salt)?
        .to_string())
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    let parsed = PasswordHash::new(hash).ok();
    parsed
        .map(|h| {
            Argon2::default()
                .verify_password(password.as_bytes(), &h)
                .is_ok()
        })
        .unwrap_or(false)
}

pub fn create_token(user_id: Uuid, secret: &str) -> anyhow::Result<String> {
    let exp = chrono::Utc::now()
        .checked_add_signed(chrono::Duration::days(30))
        .unwrap()
        .timestamp() as usize;

    let claims = Claims {
        sub: user_id.to_string(),
        exp,
    };
    Ok(encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )?)
}

pub fn decode_token(token: &str, secret: &str) -> anyhow::Result<Claims> {
    let data = decode::<Claims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &Validation::default(),
    )?;
    Ok(data.claims)
}

/// Checks an email and a new password. The error is ready to show to the user.
pub fn check_credentials(email: &str, password: &str) -> Result<(), String> {
    // Deliberately loose: one '@' with a non-empty local part and a dotted domain.
    let email_ok = match email.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && !email.contains(' ')
        }
        None => false,
    };
    if !email_ok || email.len() > 254 {
        return Err("email is not a valid address".into());
    }
    if password.chars().count() < 8 {
        return Err("password must be at least 8 characters".into());
    }
    Ok(())
}

/// Gives the account with `email` a new email and password. Its characters
/// stay with it.
pub async fn set_login(
    pool: &sqlx::PgPool,
    email: &str,
    new_email: &str,
    password: &str,
) -> anyhow::Result<()> {
    check_credentials(new_email, password).map_err(anyhow::Error::msg)?;
    let hash = hash_password(password).map_err(|e| anyhow::anyhow!(e))?;
    let updated = sqlx::query!(
        "UPDATE users SET email = $2, password_hash = $3 WHERE email = $1",
        email,
        new_email,
        hash
    )
    .execute(pool)
    .await?;
    anyhow::ensure!(updated.rows_affected() == 1, "no account uses {email}");
    Ok(())
}
