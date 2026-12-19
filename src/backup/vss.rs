use std::process::Command;

#[derive(Debug)]
pub struct VssSnapshot {
    pub shadow_id: String,
    #[allow(dead_code)]
    pub volume: String,
    pub snapshot_path: String,
    /// Já foi apagado por `release()`; o `Drop` não precisa fazer nada.
    released: bool,
}

impl VssSnapshot {
    /// Apaga o shadow copy e **espera** terminar.
    ///
    /// H: o `Drop` dispara a deleção numa thread de bloqueio e segue em frente. Se o
    /// processo terminar logo depois (daemon encerrado, máquina desligando), o shadow
    /// copy fica para trás ocupando espaço em disco para sempre. Quem tem um contexto
    /// async — `execute_backup` — chama isto no fim e aguarda de verdade.
    pub async fn release(mut self) {
        let shadow_id = self.shadow_id.clone();
        self.released = true;
        let _ = tokio::task::spawn_blocking(move || delete_shadow_copy(&shadow_id)).await;
    }
}

impl Drop for VssSnapshot {
    fn drop(&mut self) {
        if self.released {
            return;
        }
        // M: delete_shadow_copy roda PowerShell síncrono (pode levar segundos via WMI).
        // Este Drop sempre executa dentro da task async de execute_backup — chamar
        // direto bloquearia uma worker thread do Tokio inteira até o WMI responder.
        // spawn_blocking não precisa de .await para disparar (Drop é síncrono), então
        // dispara em background na thread pool bloqueante em vez de travar o worker.
        let shadow_id = self.shadow_id.clone();
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                handle.spawn_blocking(move || {
                    let _ = delete_shadow_copy(&shadow_id);
                });
            }
            Err(_) => {
                // Sem runtime Tokio ativo: melhor esforço síncrono, para não vazar
                // o shadow copy silenciosamente.
                let _ = delete_shadow_copy(&shadow_id);
            }
        }
    }
}

pub fn create_shadow_copy(volume: &str) -> Result<VssSnapshot, String> {
    // Para criar um VSS no PowerShell, precisamos especificar o drive (ex: C:\)
    let drive = if volume.ends_with('\\') || volume.ends_with('/') {
        volume.to_string()
    } else {
        format!("{}\\", volume)
    };

    // H6: Validar que o drive é um path seguro (prevenir PowerShell injection)
    if !drive.chars().all(|c| c.is_ascii_alphanumeric() || c == ':' || c == '\\' || c == '/') {
        return Err(format!("Volume inválido para VSS: {}", drive));
    }

    let script = format!(
        r#"$shadow = (Get-WmiObject -List Win32_ShadowCopy).Create('{}', 'ClientAccessible')
if ($shadow.ReturnValue -eq 0) {{
    $id = $shadow.ShadowID
    $path = (Get-WmiObject Win32_ShadowCopy | Where-Object {{ $_.ID -eq $id }}).DeviceObject
    Write-Output "$id|$path"
}} else {{
    Write-Error "Failed to create VSS snapshot. Return code: $($shadow.ReturnValue)"
}}"#,
        drive
    );

    let output = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .map_err(|e| format!("Falha ao executar powershell para VSS: {}", e))?;

    if !output.status.success() {
        return Err(format!("Erro no PowerShell ao criar VSS (Requer permissão de Administrador): {}", String::from_utf8_lossy(&output.stderr)));
    }

    let result = String::from_utf8_lossy(&output.stdout);
    let parts: Vec<&str> = result.trim().split('|').collect();
    
    if parts.len() == 2 {
        Ok(VssSnapshot {
            shadow_id: parts[0].to_string(),
            volume: drive,
            snapshot_path: parts[1].to_string(),
            released: false,
        })
    } else {
        Err(format!("Retorno inesperado do VSS: {}", result))
    }
}

pub fn delete_shadow_copy(shadow_id: &str) -> Result<(), String> {
    // H7: Validar shadow_id para prevenir PowerShell injection
    if shadow_id.contains('\'') || shadow_id.contains('"') || shadow_id.contains(';') {
        return Err(format!("Shadow ID inválido: {}", shadow_id));
    }

    let script = format!(
        r#"$shadow = Get-WmiObject Win32_ShadowCopy | Where-Object {{ $_.ID -eq '{}' }}
if ($shadow) {{ $shadow.Delete() }}"#,
        shadow_id
    );

    let output = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .map_err(|e| format!("Falha ao deletar VSS: {}", e))?;

    if output.status.success() {
        Ok(())
    } else {
        Err(format!("Falha ao deletar VSS: {}", String::from_utf8_lossy(&output.stderr)))
    }
}
