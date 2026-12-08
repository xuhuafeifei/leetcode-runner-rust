# LeetCode Runner (OpenIDEA)

Solve LeetCode problems inside [OpenIDEA](https://github.com/l0ng-ai/openidea): open statements, write code, run and submit against the official judge.

Plugin id: `fgbg.leetcode-runner` · Author: 飞哥不鸽

Requires **OpenIDEA 0.1.58+** (plugin API `^1.21`) for the coding-side SVG toolbar (`customEditor.toolbar`). Dragging the statement / editor split needs a build that includes the resizable custom-editor panes (merged after 0.1.58; use **0.1.59-nightly** or newer until the next stable).

![LeetCode Runner in OpenIDEA — solution editor, statement, and problem list](img/screenshot.png)

## Install

- From the marketplace: **Settings › Plugins › Marketplace** → search **LeetCode Runner**
- Or install the `.oiplugin` from [Releases](https://github.com/xuhuafeifei/leetcode-runner-rust/releases)

## Capabilities

OpenIDEA asks you to grant the capabilities below. Network and other high-risk ones are listed with **why** and **when**.

### Required

| Capability | Purpose | When it is used |
| --- | --- | --- |
| `net:leetcode.cn` | Talk to the Chinese LeetCode site (problems, run, submit, account). This is the default site. | Whenever you open / run / submit against leetcode.cn, and during sign-in checks. |
| `project.read` / `project.write` | Read and write solution files under the project (e.g. `.leetcode/<slug>.leetcode.*`, testcase files, applying code from a submission). | Opening a problem, editing testcases, replacing solution code. |
| `editor.read` | Know which editor file is active so Run / Submit / Testcase target the right solution. | Commands and code lenses on `*.leetcode.*` files. |
| `storage` | Cache problem lists, UI prefs (site / language), region defaults, console text. | On activate and while using the plugin. |
| `secrets` | Store the LeetCode session cookie in the system keychain as `leetcode-cookie`. The plugin writes the cookie; it does not read the secret back into plugin storage as plain text for display. | Sign-in / sign-out. Authenticated API calls use `{{secret:leetcode-cookie}}` in request headers. |
| `clipboard.read` | Import a Cookie header you copied from a signed-in browser session (“Sign In from Clipboard”). | Only when you run that sign-in action. |

### Optional

| Capability | Purpose | When it is used |
| --- | --- | --- |
| `net:leetcode.com`, `net:*.leetcode.com` | Same judge flow on the global site when you choose leetcode.com. | Site set to `.com`, or sign-in probing the other site. |
| `net:*.leetcode.cn`, `net:assets.leetcode.cn`, `net:assets.leetcode-cn.com`, `net:pic.leetcode-cn.com` | Load statement / CDN images and related assets for leetcode.cn pages. | Viewing problem statements and rich content. |
| `net:myip.ipip.net` | One-shot region hint so first-run defaults can prefer leetcode.cn + Chinese statement language when the public IP looks China-related. | On activate, only if region was never stored yet: a single `GET https://myip.ipip.net` with **no** custom headers or body. The reply is parsed for region markers; your public IP is visible to that third-party service. |

Denying `net:myip.ipip.net` is fine: the plugin falls back to Chinese defaults (aligned with required `net:leetcode.cn`) and never requires the IP lookup. You can still switch site / statement language in the UI afterward.

No other third-party network hosts are requested. Judge traffic goes to LeetCode (and its CDNs); the only non-LeetCode host is the optional `myip.ipip.net` region probe above.

## Build

```sh
cargo build --release --target wasm32-wasip2
cp target/wasm32-wasip2/release/openidea_plugin_fgbg_leetcode_runner.wasm dist/plugin.wasm
openidea-plugin pack . --key fgbg.key --publisher fgbg
```

Requires `openidea-plugin` and the Rust `wasm32-wasip2` target.

## License

Apache-2.0
