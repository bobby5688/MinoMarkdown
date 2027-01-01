# T161 / G161 · 从选区划线和写批注

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

`Notebook.tsx` 与原生右键菜单接入四色、批注、复制及可选解释。CSS Highlight 覆盖层独立于正文。

```powershell
npm.cmd test -- tests/reading-selection.test.ts tests/context-menu.test.ts --maxWorkers=4
npm.cmd run typecheck
```

第一次菜单 ID 遍历漏掉新状态。扩展原枚举后复跑 13 项通过，类型检查通过。键盘与原生复制待实机复核。

## 2027-01-01 追加实测

W3 中文、emoji 选区与改色通过，输入法体验待确认。操作、修复与保留范围见 [Windows 原生实测](windows-reading-native.md)。用户验收 PENDING。
