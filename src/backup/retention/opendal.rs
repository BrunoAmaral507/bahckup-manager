use std::future::Future;
use std::pin::Pin;

pub fn opendal_remove_recursive<'a>(
    op: &'a opendal::Operator,
    path: String,
) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
    Box::pin(async move {
        let path_with_slash = if path.ends_with('/') { path.clone() } else { format!("{}/", path) };
        if let Ok(entries) = op.list(&path_with_slash).await {
            for entry in entries {
                let child = entry.path().to_string();
                // H: a listagem inclui a própria pasta quando ela existe como objeto
                // (Google Drive). Recursar nela chamaria esta função com o mesmo caminho
                // para sempre, e a pasta nunca seria apagada.
                if child == path_with_slash || child == path {
                    continue;
                }
                if child.ends_with('/') {
                    opendal_remove_recursive(op, child).await;
                } else {
                    let _ = op.delete(&child).await;
                }
            }
        }
        let _ = op.delete(&path_with_slash).await;
        let _ = op.delete(&path).await;
    })
}
