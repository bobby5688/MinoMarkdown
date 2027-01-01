# T171 / G171 · 分句、播放队列与当前位置

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

`src/core/speech.ts` 抽出手机端的分句、停顿和文本规范化。桌面语音队列映射 DOM Range，跳过代码和图表，保留行内偏移。

```powershell
npm.cmd test -- tests/reading-speech.test.ts tests/mobile-speech.test.ts --maxWorkers=4
npm.cmd run typecheck
```

11 项通过，类型检查通过。包括中文、英文、超长无标点段落、行内公式、Mermaid 及移动端既有回归。

## 2027-01-01 追加实测

W7 实际句子推进、高亮、暂停和跳句通过。操作、修复与保留范围见 [Windows 原生实测](windows-reading-native.md)。用户验收 PENDING。
