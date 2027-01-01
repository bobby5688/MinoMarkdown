# T169 / G169 · 按需生成笔记摘要

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

`NoteExport` 只有启用并授权 AI 后才显示发送预览。单独的 `noteSummary` 请求只含所选摘录，取消、超时不妨碍普通导出。

```powershell
npm.cmd run typecheck
npm.cmd test -- --maxWorkers=4
cargo test --lib --locked --manifest-path src-tauri/Cargo.toml
npm.cmd run build
```

npm.cmd test -- tests/reading-summary.test.ts tests/reading-notes.test.ts --maxWorkers=4 定向 3 项通过。未连接真实模型，W6 实机待测。

批末检查按命令顺序记录，0 表示成功。

```text
C0 result 0
C1 result 0
 Test Files  92 passed | 1 skipped (93)
      Tests  816 passed | 1 skipped (817)
C2 result 0
test result: ok. 195 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out; finished in 3.76s
C3 result 0
[plugin entry-budget] entry chunk: 509021 bytes of 550000
✓ built in 18.04s
```

## 2027-01-01 追加实测

W6 固定响应下取消、选择保留和实际导出通过。操作、修复与保留范围见 [Windows 原生实测](windows-reading-native.md)。用户验收 PENDING。
