# T166 / G166 · 书架筛选、计时和单篇外观

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

`Shelf.tsx` 接入文件侧栏和阅读页。单篇外观在渲染阶段叠加，计时剔除后台、空闲、休眠与重复事件。

```powershell
npm.cmd run typecheck
npm.cmd test -- --maxWorkers=4
cargo test --lib --locked --manifest-path src-tauri/Cargo.toml
npm.cmd run build
```

npm.cmd test -- tests/reading-shelf.test.ts tests/reading-styles.test.ts tests/settings-sync.test.ts --maxWorkers=4 定向 26 项通过。W5 实机待测。

批末检查按命令顺序记录，0 表示成功。

```text
B0 result 0
B1 result 0
 Test Files  89 passed | 1 skipped (90)
      Tests  810 passed | 1 skipped (811)
B2 result 0
test result: ok. 195 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out; finished in 3.79s
B3 result 0
[plugin entry-budget] entry chunk: 506576 bytes of 550000
✓ built in 18.02s
```

## 2027-01-01 追加实测

W5 书架、失效条目与单篇字号通过，闲置用可控时钟验证。操作、修复与保留范围见 [Windows 原生实测](windows-reading-native.md)。用户验收 PENDING。
