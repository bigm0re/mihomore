use std::path::PathBuf;

use air_app::events::AppNotificationLevel;
use air_app::{AppEvent, RuntimeStatus};
use air_error::AppResult;

use super::context::CommandExecutionContext;
use super::shared::{
    apply_current_mihomo_status, reload_current_runtime_config_if_running,
    reload_runtime_config_if_running, runtime_is_running,
};

pub(super) async fn handle_load_profile(
    context: &CommandExecutionContext,
    path: PathBuf,
) -> AppResult<()> {
    context
        .services
        .import_profile_file_validated(&path)
        .await?;
    context
        .services
        .emit_notification(AppNotificationLevel::Success, "Profile 已加载并完成校验");
    Ok(())
}

pub(super) async fn handle_save_config(
    context: &CommandExecutionContext,
    profile: String,
) -> AppResult<()> {
    context
        .services
        .save_current_config_validated(&profile)
        .await?;
    if runtime_is_running(&context.services) {
        let needs_admin = context.services.current_config_enables_tun()?;
        let running_with_admin = context.services.mihomo.is_running_with_admin().await;
        if needs_admin && !running_with_admin {
            // 普通权限下运行的 mihomo 无法通过热重载（PUT /configs）创建 TUN 虚拟网卡，
            // 否则内核日志会报 Access is denied，而 HTTP 接口却假成功。
            // 必须先停止普通进程，再走完整提权启动（已安装且路径匹配的内核服务，或降级弹 UAC）。
            tracing::info!(
                "tun enabled while core runs without admin rights; restarting core with elevation"
            );
            let config = context.services.launch_config().await?;
            context
                .services
                .snapshots
                .set_runtime_status(RuntimeStatus::Stopping);
            let status = match context.services.mihomo.restart(config).await {
                Ok(status) => status,
                Err(error) => {
                    apply_current_mihomo_status(&context.services).await;
                    return Err(error);
                }
            };
            context.services.apply_mihomo_status(status);
            context.services.emit_notification(
                AppNotificationLevel::Success,
                "配置已保存，已以管理员权限重启内核以启用 TUN",
            );
            return Ok(());
        }
        reload_runtime_config_if_running(&context.services).await?;
        context
            .services
            .emit_notification(AppNotificationLevel::Success, "配置已保存，运行配置已重载");
        return Ok(());
    }
    context
        .services
        .emit_notification(AppNotificationLevel::Success, "配置已保存");
    Ok(())
}

pub(super) async fn handle_set_override_script_enabled(
    context: &CommandExecutionContext,
    enabled: bool,
) -> AppResult<()> {
    context.services.set_override_script_enabled(enabled)?;
    // 激活状态变更会改变下一份 runtime 配置的真实内容；立即重写并在核心运行中重载，
    // 避免 UI 开关状态和 mihomo 实际配置长时间不一致。
    context.services.write_runtime_config_validated().await?;
    reload_current_runtime_config_if_running(&context.services).await?;
    context.services.emit_notification(
        AppNotificationLevel::Success,
        if enabled {
            "覆写脚本已激活"
        } else {
            "覆写脚本已禁用"
        },
    );
    Ok(())
}

pub(super) async fn handle_save_override_script(
    context: &CommandExecutionContext,
    script: String,
    enabled: bool,
) -> AppResult<()> {
    context.services.save_override_script(&script, enabled)?;
    if enabled {
        context.services.write_runtime_config_validated().await?;
        reload_current_runtime_config_if_running(&context.services).await?;
        context.services.emit_notification(
            AppNotificationLevel::Success,
            "覆写脚本已保存，运行配置已重载",
        );
    } else {
        context
            .services
            .emit_notification(AppNotificationLevel::Success, "覆写脚本已保存");
    }
    Ok(())
}

pub(super) async fn handle_debug_override_script(
    context: &CommandExecutionContext,
    script: String,
) -> AppResult<()> {
    let contents = context.services.preview_override_script(&script)?;
    context
        .services
        .runtime
        .emit(AppEvent::OverridePreviewGenerated { contents });
    Ok(())
}
