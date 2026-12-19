use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CloudProfile {
    pub id: String,
    pub name: String,
    pub settings: CloudSettings,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Default)]
pub enum CloudProvider {
    #[default]
    S3,
    Ftp,
    Sftp,
    GoogleDrive,
}

impl CloudProvider {
    // M: antes exibido via format!("{:?}", ...) em 3 lugares — funcionava só por
    // coincidência (nomes de provedor são iguais em PT/EN), mas quebrava o padrão do
    // resto do projeto, onde todo enum exibido na UI tem um .display() próprio.
    pub fn display(&self) -> &'static str {
        match self {
            CloudProvider::S3 => "S3",
            CloudProvider::Ftp => "FTP",
            CloudProvider::Sftp => "SFTP",
            CloudProvider::GoogleDrive => "Google Drive",
        }
    }

    pub fn next(&self) -> Self {
        match self {
            CloudProvider::S3 => CloudProvider::Ftp,
            CloudProvider::Ftp => CloudProvider::Sftp,
            CloudProvider::Sftp => CloudProvider::GoogleDrive,
            CloudProvider::GoogleDrive => CloudProvider::S3,
        }
    }
    pub fn prev(&self) -> Self {
        match self {
            CloudProvider::S3 => CloudProvider::GoogleDrive,
            CloudProvider::Ftp => CloudProvider::S3,
            CloudProvider::Sftp => CloudProvider::Ftp,
            CloudProvider::GoogleDrive => CloudProvider::Sftp,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct CloudSettings {
    pub enabled: bool,
    pub provider: CloudProvider,
    pub bucket: String,
    pub region: String,
    pub endpoint: String,
    pub host: String,
    pub port: u16,
    pub access_key: String,
    pub secret_key: String,
    #[serde(default)]
    pub refresh_token: String,
}

// H: credenciais de nuvem (secret_key, access_key, refresh_token do Google) zeradas da
// memória ao dropar, mesmo tratamento já aplicado a GlobalSettings/JobConfig.encryption_key.
impl Drop for CloudSettings {
    fn drop(&mut self) {
        self.access_key.zeroize();
        self.secret_key.zeroize();
        self.refresh_token.zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_provider_display_is_not_raw_debug_output() {
        // Especificamente, não deve ser "GoogleDrive" (nome do variant em Rust).
        assert_eq!(CloudProvider::GoogleDrive.display(), "Google Drive");
        assert_eq!(CloudProvider::S3.display(), "S3");
        assert_eq!(CloudProvider::Ftp.display(), "FTP");
        assert_eq!(CloudProvider::Sftp.display(), "SFTP");
    }

    #[test]
    fn cloud_provider_next_prev_cycle_through_all_variants() {
        let start = CloudProvider::S3;
        let mut current = start.clone();
        for _ in 0..4 {
            current = current.next();
        }
        assert_eq!(current, start, "next() aplicado 4x deve voltar ao inicio (4 variantes)");
    }
}
