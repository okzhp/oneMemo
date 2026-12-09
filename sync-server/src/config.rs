use std::path::{Path, PathBuf};

use rand::RngCore;

/// 同步服务端运行时配置（通过环境变量注入，适合 Docker 一键部署）
#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub bind_addr: String,
    pub data_dir: PathBuf,
    pub jwt_secret: String,
    pub allow_register: bool,
    pub invite_code: Option<String>,
    pub max_attachment_bytes: usize,
    pub access_token_ttl_secs: i64,
    pub refresh_token_ttl_secs: i64,
}

impl ServerConfig {
    pub fn from_env() -> Result<Self, String> {
        let bind_addr =
            std::env::var("BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:8787".to_string());
        let data_dir = PathBuf::from(
            std::env::var("DATA_DIR").unwrap_or_else(|_| "./data".to_string()),
        );
        std::fs::create_dir_all(&data_dir)
            .map_err(|e| format!("failed to create DATA_DIR {}: {e}", data_dir.display()))?;

        let jwt_secret = match std::env::var("JWT_SECRET") {
            Ok(val) if !val.trim().is_empty() => val.trim().to_string(),
            _ => load_or_create_jwt_secret(&data_dir)?,
        };

        let allow_register = match std::env::var("ALLOW_REGISTER") {
            Ok(val) => !matches!(
                val.trim().to_ascii_lowercase().as_str(),
                "0" | "false" | "no" | "off"
            ),
            Err(_) => true,
        };

        let invite_code = std::env::var("INVITE_CODE")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let max_attachment_bytes = std::env::var("MAX_ATTACHMENT_BYTES")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|&n| n >= 64 * 1024)
            .unwrap_or(15 * 1024 * 1024);

        Ok(Self {
            bind_addr,
            data_dir,
            jwt_secret,
            allow_register,
            invite_code,
            max_attachment_bytes,
            access_token_ttl_secs: 15 * 60,
            refresh_token_ttl_secs: 30 * 24 * 60 * 60,
        })
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("sync.db")
    }

    pub fn blobs_dir(&self) -> PathBuf {
        self.data_dir.join("blobs")
    }
}

/// 若未通过环境变量设置 JWT_SECRET，则自动生成随机密钥并持久化到 DATA_DIR/.jwt_secret，避免重启失效
fn load_or_create_jwt_secret(data_dir: &Path) -> Result<String, String> {
    let secret_path = data_dir.join(".jwt_secret");
    if let Ok(existing) = std::fs::read_to_string(&secret_path) {
        let trimmed = existing.trim();
        if trimmed.len() >= 32 {
            return Ok(trimmed.to_string());
        }
    }

    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    let generated = hex::encode(bytes);
    std::fs::write(&secret_path, &generated)
        .map_err(|e| format!("failed to persist auto-generated jwt secret: {e}"))?;
    tracing::warn!(
        path = %secret_path.display(),
        "JWT_SECRET 未设置，已自动生成并持久化随机密钥；生产环境建议通过环境变量显式指定"
    );
    Ok(generated)
}
