use std::future::Future;
use std::pin::Pin;

pub fn sftp_remove_recursive<'a>(
    sftp: &'a russh_sftp::client::SftpSession,
    path: String,
) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
    Box::pin(async move {
        if let Ok(entries) = sftp.read_dir(&path).await {
            for entry in entries {
                let fname = entry.file_name();
                if fname == "." || fname == ".." { continue; }
                let child_path = if path.ends_with('/') { format!("{}{}", path, fname) } else { format!("{}/{}", path, fname) };
                
                // tenta ler como dir
                if sftp.read_dir(&child_path).await.is_ok() {
                    sftp_remove_recursive(sftp, child_path.clone()).await;
                } else {
                    let _ = sftp.remove_file(&child_path).await;
                }
            }
            let _ = sftp.remove_dir(&path).await;
        } else {
            let _ = sftp.remove_file(&path).await;
        }
    })
}
