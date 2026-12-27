use anyhow::{Context, Result};
use service_manager::{
    RestartPolicy, ServiceInstallCtx, ServiceLabel, ServiceManager, ServiceUninstallCtx,
};
use std::ffi::OsString;
use std::path::Path;

const SERVICE_LABEL: &str = "com.mcpserverbox.daemon";

pub fn install_service(config_path: &Path) -> Result<()> {
    let label: ServiceLabel = SERVICE_LABEL.parse()?;
    let manager = <dyn ServiceManager>::native()
        .context("failed to detect native OS service manager (systemd / Windows Service)")?;

    let exe = std::env::current_exe().context("failed to locate current executable")?;
    let abs_cfg = dunce::canonicalize(config_path).unwrap_or_else(|_| config_path.to_path_buf());

    manager.install(ServiceInstallCtx {
        label,
        program: exe,
        args: vec![
            OsString::from("run"),
            OsString::from("--config"),
            abs_cfg.into_os_string(),
        ],
        contents: None,
        username: None,
        working_directory: abs_cfg_parent(config_path),
        environment: None,
        autostart: true,
        restart_policy: RestartPolicy::OnFailure {
            delay_secs: Some(5),
        },
    })?;

    println!("System service '{}' installed successfully.", SERVICE_LABEL);
    Ok(())
}

pub fn uninstall_service() -> Result<()> {
    let label: ServiceLabel = SERVICE_LABEL.parse()?;
    let manager =
        <dyn ServiceManager>::native().context("failed to detect native OS service manager")?;
    manager.uninstall(ServiceUninstallCtx { label })?;
    println!(
        "System service '{}' uninstalled successfully.",
        SERVICE_LABEL
    );
    Ok(())
}

fn abs_cfg_parent(config_path: &Path) -> Option<std::path::PathBuf> {
    dunce::canonicalize(config_path)
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
}
