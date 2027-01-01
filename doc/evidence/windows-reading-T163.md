# T163 / G163 · 导出独立 Markdown 笔记

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

`NoteExport.tsx` 预览筛选结果或全部，复用 Rust 原生另存。`commit_note` 在写锁内拒绝所有已打开文件及硬链接别名。

```powershell
npm.cmd test -- tests/reading-notes.test.ts --maxWorkers=4
npm.cmd run typecheck
cargo test --lib --locked --manifest-path src-tauri/Cargo.toml documents::tests::a_save_never
```

导出文本及 Rust 别名保护测试各 1 项通过，类型检查通过。对话框取消、实际并发更改与失败提示仍待实机。

## 2027-01-01 追加实测

W4 原生筛选、取消和全部另存通过，写入失败由 Rust 验证。操作、修复与保留范围见 [Windows 原生实测](windows-reading-native.md)。用户验收 PENDING。
