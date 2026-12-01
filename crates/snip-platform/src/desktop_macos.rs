use anyhow::{Context, Result, ensure};
use objc2::{
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject},
};
use objc2_foundation::{NSBundle, NSError};
use std::ptr::null_mut;

#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}

pub fn configure_login_item(enabled: bool) -> Result<()> {
    ensure!(
        NSBundle::mainBundle()
            .bundleIdentifier()
            .is_some_and(|id| id.to_string() == "dev.simplesnip.desktop"),
        "请将 Simple Snip.app 放入「应用程序」，再设置开机自启动"
    );
    let class = AnyClass::get(c"SMAppService").context("系统登录项服务不可用")?;
    // SAFETY: Selectors and NSInteger status values are defined by SMAppService.h.
    unsafe {
        let service: Retained<AnyObject> = msg_send![class, mainAppService];
        let status: isize = msg_send![&*service, status];
        if (enabled && status == 1) || (!enabled && matches!(status, 0 | 3)) {
            return Ok(());
        }
        if enabled && status == 2 {
            anyhow::bail!("系统正在等待授权。请在「通用 → 登录项与扩展」中允许 Simple Snip");
        }
        let mut error: *mut NSError = null_mut();
        let out = &mut error as *mut *mut NSError;
        let applied: bool = if enabled {
            msg_send![&*service, registerAndReturnError: out]
        } else {
            msg_send![&*service, unregisterAndReturnError: out]
        };
        let current: isize = msg_send![&*service, status];
        if enabled && current == 2 {
            anyhow::bail!("系统正在等待授权。请在「通用 → 登录项与扩展」中允许 Simple Snip");
        }
        ensure!(
            applied,
            "{}",
            error.as_ref().map_or_else(
                || "系统未接受登录项设置".to_owned(),
                |error| error.localizedDescription().to_string(),
            )
        );
    }
    Ok(())
}

pub fn open_login_item_settings() {
    if let Some(class) = AnyClass::get(c"SMAppService") {
        // SAFETY: Public SMAppService class method, called on the UI thread.
        unsafe {
            let _: () = msg_send![class, openSystemSettingsLoginItems];
        }
    }
}
