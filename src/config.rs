use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub jwt_secret: String,
    pub port: u64,
    pub enable_swagger: bool,
}

impl Config {
    pub fn from_env() -> Self {
        let env_name = env::var("APP_ENV").unwrap_or_else(|_| "development".into());
        let default_enable_swagger = env_name.to_lowercase() != "production";
        let enable_swagger = env::var("ENABLE_SWAGGER")
            .map(|v| v.to_lowercase() == "true" || v == "1")
            .unwrap_or(default_enable_swagger);

        Self {
            database_url: env::var("DATABASE_URL").expect("Database Url Not Found!!!"),
            jwt_secret: env::var("JWT_SECRET").expect("JWT Secret Not Found!!!"),
            port: env::var("PORT")
                .unwrap_or_else(|_| "8080".into())
                .parse()
                .expect("Port Not Found!!!"),
            enable_swagger,
        }
    }
}
