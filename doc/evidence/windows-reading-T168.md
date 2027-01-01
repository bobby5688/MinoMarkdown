# T168 / G168 · 从回答跳回原文

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

`AiDrawer.tsx` 在已渲染回答下提供出处按钮。`Reader.tsx` 保留跳转前位置并暂停临时跳转写入，返回后恢复焦点。

```powershell
npm.cmd test -- tests/ai-citations.test.ts tests/ai-sources.test.ts tests/reading-progress.test.ts --maxWorkers=4
npm.cmd run typecheck
```

6 项通过，类型检查通过。模板文本遍历排除链接、代码与按钮，过期版本和失联 DOM 节点均拒绝定位。

## 2027-01-01 追加实测

W6 有效、无效、过期引用及返回通过。操作、修复与保留范围见 [Windows 原生实测](windows-reading-native.md)。用户验收 PENDING。
