# T157 / G157 · 统一 Markdown 段落定位

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

`anchors.ts` 建立只读视图共享的段落索引，选区以 UTF-16 偏移还原。

```powershell
npm.cmd test -- tests/reading-anchor.test.ts --maxWorkers=4
npm.cmd run typecheck
```

2 项通过，类型检查通过。使用合成 DOM 和跨格式中文选区。

## 2027-01-01 追加实测

W1–W3 两种视图定位通过，已排除编辑器隐藏菜单。操作、修复与保留范围见 [Windows 原生实测](windows-reading-native.md)。用户验收 PENDING。
