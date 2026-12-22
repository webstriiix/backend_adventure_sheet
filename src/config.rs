use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub jwt_secret: String,
    pub port: u64,
    pub enable_swagger: bool,
    pub admin_token: Option<String>,
    /// `ENABLE_SIGNUP`: whether `/signup` creates accounts.
    pub enable_signup: bool,
    /// `REQUIRE_LOGIN`: whether the compendium is only served to logged-in users.
    pub require_login: bool,
}

/// Reads an on/off variable. A value that is neither stops the server, so a
/// typo cannot leave signup open.
fn env_flag(name: &str, default: bool) -> bool {
    match env::var(name) {
        Ok(value) => {
            parse_flag(&value, default).unwrap_or_else(|| panic!("{name} must be true or false"))
        }
        Err(_) => default,
    }
}

fn parse_flag(value: &str, default: bool) -> Option<bool> {
    match value.trim().to_lowercase().as_str() {
        "" => Some(default),
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

impl Config {
    pub fn from_env() -> Self {
        let enable_swagger = env::var("ENABLE_SWAGGER")
            .map(|v| v.to_lowercase() == "true" || v == "1")
            .unwrap_or(false);

        let admin_token = env::var("ADMIN_TOKEN").ok().and_then(|t| {
            let trimmed = t.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        });

        Self {
            database_url: env::var("DATABASE_URL").expect("Database Url Not Found!!!"),
            jwt_secret: env::var("JWT_SECRET").expect("JWT Secret Not Found!!!"),
            port: env::var("PORT")
                .unwrap_or_else(|_| "8080".into())
                .parse()
                .expect("Port Not Found!!!"),
            enable_swagger,
            admin_token,
            enable_signup: env_flag("ENABLE_SIGNUP", true),
            require_login: env_flag("REQUIRE_LOGIN", false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_flag;

    #[test]
    fn flags_reject_anything_but_on_and_off() {
        assert_eq!(parse_flag(" True ", false), Some(true));
        assert_eq!(parse_flag("0", true), Some(false));
        assert_eq!(parse_flag("", true), Some(true));
        assert_eq!(parse_flag("flase", true), None);
    }
}
