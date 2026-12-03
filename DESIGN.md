# leetcode-runner-rust — 设计稿 v0

> OpenIDEA 插件（Rust → WebAssembly 组件）。目标：把旧 JetBrains 版 leetcode-runner 的刷题主流程重做一遍，去掉调试器，去掉灵神题单，国际化优先。

## 1. 定位

- 一个**刷题**插件，不是 IDE 增强插件：拉题 → 写码 → 跑样例 → 提交 → 看结果 → 看题解/历史。
- 英文是**源语言**，中文是一份完整翻译，其它语言回退英文。
- 不做：断点调试、灵神题单/灵神文章、自动规划刷题。

## 2. 功能清单

| 旧版功能 | 新版 | 说明 |
| - | - | - |
| 登录（内嵌浏览器取 Cookie） | 保留，重做 | 沙箱里没有浏览器，改为「打开浏览器 + 粘贴 Cookie」，存系统钥匙串，显式过期检测 |
| 代码编写 / 官方模板 | 保留 | 文件头带题目元信息，可选把题面写进注释 |
| 运行（interpret_solution） | 保留 | 用测试用例文件或官方样例 |
| 提交（submit + 轮询） | 保留，重做等待模型 | 不猜状态，拿到 status_code 才渲染 |
| 测试用例更换 | 保留 | `.leetcode/<slug>.testcase.txt`，可编辑 |
| 运行结果显示 | 保留 | 独立结果面板，用例级对比 |
| 题解展示 | 保留 | 题解列表 + 正文渲染（HTML 面板） |
| 提交记录展示 | 保留 | 列表 + 详情 + 一键应用代码 |
| 代码替换 / 用例替换 | 保留 | 应用代码前弹确认，避免覆盖手写代码 |
| 大批量题目检索 | 保留，简化 | 服务端搜索 + 本地全量缓存；不再引入 Lucene |
| 核心代码断点调试 | **去掉** | — |
| 深度刷题：Hot100 / 面试 150 | 待定（建议保留） | 静态题单，成本低 |
| 深度刷题：竞赛题（lc-rating） | 待定（建议延后） | 依赖外部数据源 + 定时更新 |
| 深度刷题：灵神题单 / 灵神文章 | **去掉** | — |
| 复习（间隔重复，SQLite） | 待定（建议延后） | 沙箱无 SQLite，需改成 storage JSON |
| 个人主页 / 解题进度 | 待定（低优先） | 账号状态先做，进度盘延后 |
| Boss Key（老板键） | **去掉** | 与刷题无关 |
| 自动规划刷题 | **去掉** | 旧版也没实现 |

## 3. 旧版的陋习 → 新版的硬规则

| 旧版问题 | 新版规则 |
| - | - |
| `LeetcodeClient` 900+ 行上帝类 | 一个端点一个函数，transport / endpoint / domain 分层 |
| 单例 + 静态可变状态 | 无全局可变状态；状态只存在 storage 里，键名常量集中并带版本 |
| `userStatus` 缓存导致假登录 | 登录态只有两个来源：钥匙串有 Cookie + 一次真实校验；过期就明说 |
| 异常即 `RuntimeException` → 弹窗 | 错误是枚举，带 i18n key 和建议动作；技术细节只进日志 |
| 站点硬编码在 `LeetcodeApiUtils` | `Site` 抽象，cn / com 各自 Cookie 与缓存 |
| 同步 HTTP 直接跑在 UI 线程 | 所有网络调用包在 task 里，报告进度，不阻塞界面 |
| 逻辑与 Swing/Editor 组件纠缠 | 命令层只做「解析参数 → 调 service → 刷面板」，service 尽量纯函数 |
| 中文字符串写死在代码里 | 所有用户可见文案走 i18n catalog，CI 校验两份键集一致 |
| 大量魔法字符串 key | 常量集中 + 前缀命名（`view.*` / `meta.*` / `pending.*`） |
| Cloudflare 弹窗轰炸 | 统一成一个「被拦截」错误态，面板里给自助指引 |
| 没有测试 | 纯逻辑单测 + mock host 流程测试，CI 跑 `cargo test` |
| 版本升级清缓存 | storage 带 schema 版本，升级走迁移 |

## 4. 架构

```
src/
  lib.rs        # Plugin impl：命令表 + Views impl（薄）
  commands/     # 每条命令一个模块：login / open / run / submit / search / solutions / history / settings
  api/          # transport（fetch + 头 + 错误映射）、graphql 文档、端点函数（返回 typed model）
  domain/       # 模型、判题状态机、slug/id 解析、语言表、题单
  ui/           # 面板 HTML：statement / result / solutions / history / login / search
  i18n/         # catalog + tr()
  config.rs     # settings 读取、storage 键、版本迁移
  workspace.rs  # 文件路径、模板生成、写入/替换
```

数据流（单向）：

```
命令 / 面板按钮
   → service（调 api，纯逻辑可测）
   → 写 storage（view.* / meta.* / pending.*）
   → host::refresh_view + notify
```

面板不直接发请求；按钮只发「命令 id」，由命令层决定做什么。这样逻辑只有一份，命令和面板行为一致。

## 5. i18n

- 源语言英文：`locales/en.json`；中文：`locales/zh-CN.json`。manifest 里的英文源串由 IDE 自动翻译。
- 运行时文案：`i18n::tr("run.accepted")`，缺键回退英文并记日志。
- 语言取自 `host::locale()`（如 `zh-CN` → 中文，其余英文）。
- 数字/日期/百分比按 locale 格式化；不拼接语序相关的句子（用整句模板 + 参数）。
- CI 测试：两个 catalog 键集必须一致（防止漏翻）。
- 术语表：problem / solution / submission / verdict / testcase / contest。

## 6. 判题与等待（关键设计）

约束：单次调用 5 s（开 task 60 s）；沙箱里**可能没有 sleep**；不能被 UI 阻塞。

方案（推荐 C，先 spike 验证）：

- **A. 提交即回**：拿 `submission_id` 就返回，面板显示「判题中」，用户点刷新。
- **B. 一次等到**：开 task 轮询到出结果（需要 sleep，或密集轮询）。
- **C. 混合**：提交后在同一 task 内最多轮询 ~15 s；没出结果就落 `pending.<slug>`，面板给「刷新结果」，并允许在结果面板打开时自动再拉一次。

Spike（1 小时，先做）：wasm 里 `std::thread::sleep` 到底能不能用；能就选 B，不能选 C。

不论哪种，结果渲染都只认 `status_code`；`state` 只当「还没好」。

## 7. 文件与存储

项目内：

```
.leetcode/
  two-sum.cpp
  two-sum.testcase.txt
```

storage（64 MiB 上限，全量题单 JSON 约 2–3 MB，够用）：

| 键 | 内容 |
| - | - |
| `v1/site`, `v1/lang`, `v1/dir` | 用户偏好镜像（设置页是主源） |
| `v1/csrf.<host>` | 从 Set-Cookie 学到的 csrftoken |
| `v1/meta.<site>.<slug>` | 题号、标题、样例输入、语言 |
| `v1/pending.<slug>` | 未取回的判题 id |
| `v1/catalog.<site>` | 题目列表缓存 + 抓取时间 |
| `view.statement`, `view.result`, `view.solutions` | 面板内容 |

## 8. 里程碑

| 阶段 | 内容 | 产出 |
| - | - | - |
| M0 spike | wasm 构建链路、sleep 探测、host::fetch 打 leetcode.cn | 技术结论 |
| M1 demo | 登录 + 打开题目 + 运行 + 结果面板，全英文 + 中文 catalog | 可演示 |
| M2 | 提交 + 提交历史 + 题解 | 主流程完整 |
| M3 | 搜索/题单/账号/复习（按拍板结果） | 功能补齐 |

## 9. 待拍板

1. 深度刷题：Hot100 / 面试 150 留不留？竞赛题做不做？
2. 复习（间隔重复）要不要？要的话接受「storage JSON」而不是 SQLite。
3. 判题等待选 A/B/C（或先 spike 再定）。
4. 题面图片：允许额外 `net:` 权限把图拉下来转 data URI（否则图片裂）。
5. 文件命名：`.leetcode/<slug>.<ext>` 还是按站点/语言分目录。
6. 是否发市场（决定 plugin id 前缀与签名 key）。
