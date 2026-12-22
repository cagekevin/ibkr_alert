//! 日志落盘。Owner：`src/logging.rs`（CLI 与 Tauri 两个入口共用的唯一初始化点）。
//!
//! 背景：Tauri 是正式入口，但它此前**没有初始化 tracing**——代码里所有
//! `info!`/`warn!` 全部空转，一条都没落地。CLI 虽有初始化但只打到终端，
//! 关掉窗口就没了。出「信号晚推这类问题事后无据可查」，故统一在此落盘。
//!
//! 写 `data/app.log`，按天滚动（`app.log.YYYY-MM-DD`），不入库。
//! 级别走 `RUST_LOG`（默认 info）。终端与文件双写；文件的 guard 故意泄漏，
//! 与进程同寿——日志要活到最后一刻，drop 只会提前 flush。

use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

/// 初始化日志，写到 `log_dir/data/app.log`。调用方必须传**可写**的项目根——
/// 双击 .app 时 cwd 是 `/`（只读），不能用相对路径，否则 tracing-appender 初始化直接 panic。
/// 进程级调用一次即可；重复调用不 panic（第二次被忽略）。
pub fn init_logging(log_dir: &std::path::Path) {
    let data_dir = log_dir.join("data");
    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        eprintln!("log dir {} unwritable: {e}; logging to stderr only", data_dir.display());
        return;
    }
    let file_appender = tracing_appender::rolling::daily(&data_dir, "app.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .with(tracing_subscriber::fmt::layer().with_writer(non_blocking).with_ansi(false))
        .try_init();

    std::mem::forget(guard);
}
