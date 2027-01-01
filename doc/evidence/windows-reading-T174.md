# T174 / G174 · 可选的章节翻译队列

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

`translation.ts` 按标题划分章节，提取可预览的正文，移除代码、数学公式、链接目标和隐藏内容。队列一次发送一段，使用 `aiAssistant.ts` 的现有 AI 客户端与授权开关。每段 60 秒超时，取消后丢弃迟到回复。缓存按文档隔离，保留版本、位置、请求文本、语言和模型配置。

```powershell
npm.cmd test -- tests/reading-translation.test.ts tests/reading-summary.test.ts tests/ai-assistant.test.ts tests/ai-prompts.test.ts --maxWorkers=4
npm.cmd run typecheck
npm.cmd test -- tests/reading-translation.test.ts
```

4 个测试文件共 82 项通过，类型检查通过。固定响应验证首次 3 次请求、失败后重试 1 次、修改另一段后更新 1 次。超长纯文字样本暴露出 URL 过滤表达式回溯问题。限制协议名长度后重跑队列 4 项均通过，用时 63 ms。未连接真实服务。

W9 联合验证见 T175，用户验收 PENDING。
