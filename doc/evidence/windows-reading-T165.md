# T165 / G165 · 书架记录与文件授权

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

`reading.rs` 使用独立书架表。重开校验本地条目 ID、路径和版本，内容改变时释放候选令牌并要求重新选择。应用内移动更新路径。

```powershell
cargo test --lib --locked --manifest-path src-tauri/Cargo.toml reading::
```

4 项通过。模拟 505 本同名书与原收藏、未知 ID、路径复用及丢失文件。

## 2027-01-01 追加实测

W5 打开 21 个文件后收藏仍可重开。操作、修复与保留范围见 [Windows 原生实测](windows-reading-native.md)。用户验收 PENDING。
