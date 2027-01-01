# T162 / G162 · 批注侧栏与重新定位

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

右侧批注页按原文位置排列，支持查找、颜色筛选、编辑、重绑预览、删除、清空和刷新。

```powershell
npm.cmd test -- tests/reading-annotations.test.ts tests/reading-anchor.test.ts --maxWorkers=4
npm.cmd run typecheck
```

3 项通过，类型检查通过。重绑使用新对象，取消保留旧摘录。旧版本更新见 T160。

## 2027-01-01 追加实测

W3 搜索、保留旧摘录、预览和重新定位通过。操作、修复与保留范围见 [Windows 原生实测](windows-reading-native.md)。用户验收 PENDING。
