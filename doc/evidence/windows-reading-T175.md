# T175 / G175 · 双语对照视图与回归

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

在 `Bilingual.tsx` 加入独立的双语侧栏，可选择章节和语言，核对范围后逐段翻译。单击摘录可定位原文，关闭侧栏恢复进入前的位置。切换章节、语言或模型会取消未完成请求，译文只以纯文本显示在阅读侧栏。

[Windows 实测与产物](windows-reading-native.md)记录了 W1–W9 的操作、四项续读与索引修复、失败重试、修改后只翻译一段及 HTML 导出检查。回归涉及 `reading-anchor`、`reading-preview`、`reading-resume`、`reading-translation`、`reading-bilingual`。

```powershell
npm.cmd run typecheck
npm.cmd test -- --maxWorkers=4
cargo test --lib --locked --manifest-path src-tauri/Cargo.toml
npm.cmd run build
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\build.ps1
.\install.bat --dry-run
```

三次全量检查分别通过 836、838、839 项前端测试。后两轮增加预览节点、外观恢复与隐藏菜单回归。每轮 Rust 通过 197 项，类型和构建检查通过。最终结果如下。

```text
F30 result 0
F31 result 0
 Test Files  99 passed | 1 skipped (100)
      Tests  839 passed | 1 skipped (840)
F32 result 0
test result: ok. 197 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out; finished in 5.33s
F33 result 0
[plugin entry-budget] entry chunk: 509710 bytes of 550000
✓ built in 38.99s
```

正式构建及安装入口预演通过。未执行安装。

W9 隔离版通过，使用固定 AI 响应，用户验收 PENDING。
