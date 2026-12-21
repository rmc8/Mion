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
}
