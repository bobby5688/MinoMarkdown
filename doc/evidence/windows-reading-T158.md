# T158 / G158 · 持久化 Markdown 进度

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

`reading.rs` 使用独立有界版本表与活动窗口文件令牌，沿用 `positions::relocate`。

```powershell
cargo test --lib --locked --manifest-path src-tauri/Cargo.toml reading::
cargo test --lib --locked --manifest-path src-tauri/Cargo.toml positions::
```

新增 2 项及旧记录 6 项均通过。损坏、未知版本、父目录迁移、比例与无效令牌使用临时数据。

## 2027-01-01 追加实测

W1–W2 重启、从头阅读与改名迁移通过。操作、修复与保留范围见 [Windows 原生实测](windows-reading-native.md)。用户验收 PENDING。
