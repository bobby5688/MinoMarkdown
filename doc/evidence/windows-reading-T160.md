# T160 / G160 · 建立独立的批注存储

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

`reading_notes` 校验当前窗口的文件令牌、磁盘版本与批注版本。损坏、超限和旧版本更新均拒绝覆盖。

```powershell
cargo test --lib --locked --manifest-path src-tauri/Cargo.toml reading::
```

3 项通过。临时目录覆盖版本冲突、同路径改文、另存、无效目标、清空。窗口并发采用旧版本请求模拟。

## 2027-01-01 追加实测

W3 改注、重启、身份确认和重绑通过。操作、修复与保留范围见 [Windows 原生实测](windows-reading-native.md)。用户验收 PENDING。
