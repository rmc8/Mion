use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Mion {
    #[env("DATA_DIR", default = "storage/app")]
    pub data_dir: String,

    #[env("MEDIA_DIR", default = "storage/app/media")]
    pub media_dir: String,

    #[env("STATIC_DIR", default = "../web/build")]
    pub static_dir: String,

    #[env("POLL_INTERVAL_SECONDS", default = 3600)]
    pub poll_interval_seconds: u64,

    #[env("MAX_PARALLEL_DOWNLOADS", default = 2)]
    pub max_parallel_downloads: usize,

    #[env("COOKIE_SECURE", default = false)]
    pub cookie_secure: bool,

    #[env("ALLOW_PRIVATE_URLS", default = false)]
    pub allow_private_urls: bool,

    #[env("OIDC_ENABLED", default = false)]
    pub oidc_enabled: bool,

    #[env("OIDC_PROVIDER_NAME", default = "SSO")]
    pub oidc_provider_name: String,

    #[env("OIDC_ISSUER_URL", default = "")]
    pub oidc_issuer_url: String,

    #[env("OIDC_CLIENT_ID", default = "")]
    pub oidc_client_id: String,

    #[env("OIDC_CLIENT_SECRET", default = "")]
    pub oidc_client_secret: String,

    #[env("OIDC_REDIRECT_URI", default = "")]
    pub oidc_redirect_uri: String,

    #[env("OIDC_SCOPES", default = "openid email profile")]
    pub oidc_scopes: String,

    #[env("OIDC_AUTO_REGISTER", default = true)]
    pub oidc_auto_register: bool,
}
