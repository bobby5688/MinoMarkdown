# T159 / G159 · 跨会话恢复与从头阅读

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

`Reader.tsx` 只在已保存且完整的阅读视图挂载。`progress.ts` 防抖、切换清理、关闭前刷新。

```powershell
npm.cmd test -- tests/reading-progress.test.ts tests/reading-mode.test.ts tests/large-document.test.ts --maxWorkers=4
npm.cmd run typecheck
```

12 项通过，类型检查通过。用模拟时钟检查延迟恢复、关闭、手动滚动、重置与标签切换。W1/W2 的 WebView 布局待测。

## 2027-01-01 追加实测

W1–W2 第 53、74、4,312 段及改名后位置恢复通过。操作、修复与保留范围见 [Windows 原生实测](windows-reading-native.md)。用户验收 PENDING。
