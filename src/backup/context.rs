use tokio::sync::mpsc::UnboundedSender;
use crate::i18n::Locale;

pub struct UploadContext<'a> {
    pub tx: &'a UnboundedSender<String>,
    pub locale: &'a Locale,
    pub debug_log: bool,
    pub cloud_folder: &'a str,
    pub job_id: Option<&'a str>,
    /// Caminhos relativos a enviar, quando quem chama já sabe quais são. `None` manda
    /// varrer a pasta. No envio direto a varredura ignorava as regras de "Ignorar
    /// Padrões" e subia o arquivo excluído para a nuvem — medido no e2e.
    pub only: Option<&'a [String]>,
}
