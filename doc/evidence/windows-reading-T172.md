# T172 / G172 · 朗读控件、跟随与定时

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

`ListenBar.tsx` 和 `player.ts` 按句播放、暂停、切换、调速、跟读和定时。切换文档会销毁控件及语音队列。

```powershell
npm.cmd run typecheck
npm.cmd test -- --maxWorkers=4
cargo test --lib --locked --manifest-path src-tauri/Cargo.toml
npm.cmd run build
```

npm.cmd test -- tests/reading-player.test.ts tests/reading-speech.test.ts tests/mobile-speech.test.ts --maxWorkers=4 定向 13 项通过。W7 真正出声、定时与两窗口操作待实机。

批末检查按命令顺序记录，0 表示成功。

```text
D0 result 0
D1 result 0
 Test Files  94 passed | 1 skipped (95)
      Tests  821 passed | 1 skipped (822)
D2 result 0
test result: ok. 197 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out; finished in 3.81s
D3 result 0
[plugin entry-budget] entry chunk: 509030 bytes of 550000
✓ built in 18.26s
```

## 2027-01-01 追加实测

W7 定时、跟随和切换通过，断网试听、无语音环境 PENDING。操作、修复与保留范围见 [Windows 原生实测](windows-reading-native.md)。用户验收 PENDING。
