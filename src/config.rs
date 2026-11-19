use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub jwt_secret: String,
    pub port: u64,
    pub enable_swagger: bool,
    pub admin_token: Option<String>,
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
        }
    }
}
