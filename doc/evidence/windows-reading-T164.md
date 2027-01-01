# T164 / G164 · 验证离线阅读全过程

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

A 批 · `reading-offline.test.ts` 在临时目录模拟保存、改名、重开、丢失定位和重绑导出。

```powershell
npm.cmd run typecheck
npm.cmd test -- --maxWorkers=4
cargo test --lib --locked --manifest-path src-tauri/Cargo.toml
npm.cmd run build
```

合成长文超过 20 万字符，核对原文和 mtime 一致。W1–W4 的位置、筛选与覆盖保护经分层测试，未执行 WebView 实机重启或原生对话框。

批末检查按命令顺序记录，0 表示成功。

```text
A0 result 0
A1 result 0
 Test Files  88 passed | 1 skipped (89)
      Tests  808 passed | 1 skipped (809)
A2 result 0
test result: ok. 194 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out; finished in 3.83s
A3 result 0
[plugin entry-budget] entry chunk: 505815 bytes of 550000
✓ built in 17.78s
```

## 2027-01-01 追加实测

W1–W4 已复测，WebView2 离线通过，系统断网及原生冲突操作 PENDING。操作、修复与保留范围见 [Windows 原生实测](windows-reading-native.md)。用户验收 PENDING。
