# T170 / G170 · Windows 本机语音适配

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

`speech.rs` 通过单一 COM 线程调用本机 SAPI，限制为系统安装的 Microsoft 桌面令牌，只读纯文本。窗口销毁会清空自己的语音会话。

```powershell
cargo test --lib --locked --manifest-path src-tauri/Cargo.toml speech:: -- --nocapture
```

首次因测试程序间接导入 TaskDialogIndirect 无法启动。改用通知回调解耦后 2 项通过，本机枚举到 2 个语音。未出声，未下载模型。

## 2027-01-01 追加实测

W7–W8 枚举、SAPI 回调与跨窗口互斥通过。操作、修复与保留范围见 [Windows 原生实测](windows-reading-native.md)。用户验收 PENDING。
