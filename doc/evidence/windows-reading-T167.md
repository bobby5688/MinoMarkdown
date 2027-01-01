# T167 / G167 · 为已发送段落建立引用表

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

`sources.ts` 在裁切后编号，同一请求的各部分共用映射。只给能和阅读视图唯一匹配的段落与解释选区编号。

```powershell
npm.cmd test -- tests/ai-sources.test.ts tests/ai-assistant.test.ts tests/ai-prompts.test.ts --maxWorkers=4
npm.cmd run typecheck
```

78 项通过，类型检查通过。合成响应覆盖多轮隔离、截断、分段与取消。复杂排版无法精确匹配时保留无编号原文。

## 2027-01-01 追加实测

W6 固定回答校验编号，未连接真实服务。操作、修复与保留范围见 [Windows 原生实测](windows-reading-native.md)。用户验收 PENDING。
