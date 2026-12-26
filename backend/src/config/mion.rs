use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Mion {
    #[env("DATA_DIR", default = "storage/app")]
    pub data_dir: String,

    #[env("MEDIA_DIR", default = "storage/app/media")]
    pub media_dir: String,

    #[env("MEDIA_DISK", default = "local")]
    pub media_disk: String,

    #[env("S3_ENDPOINT", default = "")]
    pub s3_endpoint: String,

    #[env("S3_BUCKET", default = "")]
    pub s3_bucket: String,

    #[env("S3_REGION", default = "us-east-1")]
    pub s3_region: String,

    #[env("S3_ACCESS_KEY_ID", default = "")]
    pub s3_access_key_id: String,

    #[env("S3_SECRET_ACCESS_KEY", default = "")]
    pub s3_secret_access_key: String,

    #[env("S3_PREFIX", default = "")]
    pub s3_prefix: String,

    #[env("S3_ALLOW_HTTP", default = false)]
    pub s3_allow_http: bool,

    #[env("S3_VIRTUAL_HOSTED_STYLE", default = false)]
    pub s3_virtual_hosted_style: bool,

    #[env("STATIC_DIR", default = "../web/build")]
    pub static_dir: String,

    #[env("POLL_INTERVAL_SECONDS", default = 3600)]
    pub poll_interval_seconds: u64,

    #[env("MAX_PARALLEL_DOWNLOADS", default = 2)]
    pub max_parallel_downloads: usize,

    #[env("MEDIA_PROXY_ENABLED", default = true)]
    pub media_proxy_enabled: bool,

    #[env("MEDIA_PROXY_REFERER", default = "")]
    pub media_proxy_referer: String,

    #[env("MEDIA_PROXY_TIMEOUT_SECONDS", default = 30)]
    pub media_proxy_timeout_seconds: u64,

    #[env("AUDIO_TRANSCODE_ENABLED", default = false)]
    pub audio_transcode_enabled: bool,

    #[env("FFMPEG_BINARY", default = "ffmpeg")]
    pub ffmpeg_binary: String,

    #[env("AUDIO_TRANSCODE_CACHE_ENABLED", default = true)]
    pub audio_transcode_cache_enabled: bool,

    #[env("AUDIO_CUT_ENABLED", default = false)]
    pub audio_cut_enabled: bool,

    #[env("YTDLP_ENABLED", default = false)]
    pub ytdlp_enabled: bool,

    #[env("YTDLP_BINARY", default = "yt-dlp")]
    pub ytdlp_binary: String,

    #[env("YTDLP_COOKIES_FILE", default = "")]
    pub ytdlp_cookies_file: String,

    #[env("YTDLP_AUDIO_QUALITY", default = "5")]
    pub ytdlp_audio_quality: String,

    #[env("YTDLP_EXTRA_ARGS", default = "")]
    pub ytdlp_extra_args: String,

    #[env("YTDLP_REDOWNLOAD_DAYS", default = 0)]
    pub ytdlp_redownload_days: i64,

    #[env("YTDLP_RETRY_MAX", default = 2)]
    pub ytdlp_retry_max: i64,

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

    #[env("SPONSORBLOCK_ENABLED", default = true)]
    pub sponsorblock_enabled: bool,

    #[env("SPONSORBLOCK_API_URL", default = "https://sponsor.ajay.app")]
    pub sponsorblock_api_url: String,

    #[env("SPONSORBLOCK_CATEGORIES", default = "sponsor,selfpromo")]
    pub sponsorblock_categories: String,

    #[env("PODCASTINDEX_KEY", default = "")]
    pub podcastindex_key: String,

    #[env("PODCASTINDEX_SECRET", default = "")]
    pub podcastindex_secret: String,

    #[env("PODCASTINDEX_API_URL", default = "https://api.podcastindex.org/api/1.0")]
    pub podcastindex_api_url: String,

    #[env("ITUNES_API_URL", default = "https://itunes.apple.com")]
    pub itunes_api_url: String,

    #[env("VECTOR_BACKEND", default = "sqlite")]
    pub vector_backend: String,

    #[env("QDRANT_URL", default = "")]
    pub qdrant_url: String,

    #[env("QDRANT_API_KEY", default = "")]
    pub qdrant_api_key: String,

    #[env("QDRANT_COLLECTION", default = "mion_transcripts")]
    pub qdrant_collection: String,

    #[env("PROXY_AUTH_ENABLED", default = false)]
    pub proxy_auth_enabled: bool,

    #[env("PROXY_AUTH_HEADER", default = "x-forwarded-user")]
    pub proxy_auth_header: String,
}
