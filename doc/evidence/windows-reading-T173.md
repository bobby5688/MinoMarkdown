# T173 / G173 · 组合回归、构建与交接

2027-01-01 · Windows x64 · windows 9953a14 + 本地工作区 · Node 22.23.2

E 批在 Windows 11 x64 执行，Rust 1.100.1，npm 10.9.8。复核主题见[交接报告](../16-Windows长文阅读交接.md)。修正原文重复时对用户明确选择的记录、引用临时跳转与标签滚动位置隔离、关窗计时写入、语音指令顺序。新增重复上下文和移动冲突测试。

- package-lock.json SHA-256 为 BF80BA71E487332E90F12A49F9F32B227D3A5675BC2C4F36DB30018C45272333
- src-tauri/Cargo.lock SHA-256 为 5CBC1794C4F973CBDDD42A9DD720B720F7FAA820510A4CF0D32530C9E659A779

```powershell
npm.cmd run typecheck
npm.cmd test -- --maxWorkers=4
cargo test --lib --locked --manifest-path src-tauri/Cargo.toml
npm.cmd run build
npm.cmd run tauri -- build -- --locked
Get-FileHash -Algorithm SHA256 -LiteralPath src-tauri/target/release/bundle/nsis/Mino_1.1.0_x64-setup.exe,src-tauri/target/release/mino-markdown.exe
git diff --check
rustfmt --edition 2021 --check src-tauri/src/reading.rs src-tauri/src/speech.rs
```

按以上顺序运行前四项，批末日志摘要如下。

```text
E0 result 0
E1 result 0
 Test Files  94 passed | 1 skipped (95)
      Tests  822 passed | 1 skipped (823)
E2 result 0
test result: ok. 197 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out; finished in 5.50s
E3 result 0
[plugin entry-budget] entry chunk: 509138 bytes of 550000
✓ built in 27.81s
```

Tauri 构建退出码 0。新包与此前 15:32 生成的安装包哈希不同。

Windows x64 主程序通过 PE 头检查。NSIS 安装包未签名。两项产物都由本轮构建生成，未执行安装。

- 安装包 `src-tauri/target/release/bundle/nsis/Mino_1.1.0_x64-setup.exe`，65,172,448 字节，生成于 2027-01-01 17:37:28。SHA-256 为 `9EB288422FBAD2ECDC133FF2B265007C711E092314C156EA1C88B5E6F05B9170`。
- 主程序 `src-tauri/target/release/mino-markdown.exe`，76,725,760 字节，生成于 2027-01-01 17:37:28。SHA-256 为 `60584BC763D8BCF7A2AC73029F3622B6EE9900DA0353AD902DCCFA440E709A31`。

浏览器复查使用 Vite 仅在内存中替换预览样本和令牌。Chrome 本地预览分别在普通阅读、关闭工具的长文基线、开启工具的长文模式运行。每次选择首个长于 5 字的段落，验证高亮、摘录、编辑和切回大纲。原生验证范围见交接报告。

```jsonl
{"mode":"visual","first":9058,"scroll":1301,"blocks":2,"quoted":true,"unchanged":true,"highlight":1,"edited":true,"outline":true,"sourceUnchanged":true}
{"mode":"baseline","first":1291,"scroll":1288,"blocks":4000}
{"mode":"quick","first":881,"scroll":1291,"blocks":4000,"quoted":true,"unchanged":true,"highlight":1,"edited":true,"outline":true,"sourceUnchanged":true}
```

## 2027-01-01 追加实测

W1–W8 原生覆盖及正式打包见补测记录，W4、W7 余项 PENDING。操作、修复与保留范围见 [Windows 原生实测](windows-reading-native.md)。本页记录 E 批的历史产物，最新安装包摘要见 [F 批交接](../16-Windows长文阅读交接.md)。用户验收 PENDING。
