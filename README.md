# LeetCode Runner (OpenIDEA)

Solve LeetCode problems inside [OpenIDEA](https://github.com/l0ng-ai/openidea): open statements, write code, run and submit against the official judge.

Plugin id: `fgbg.leetcode-runner`

## Install

- From the marketplace: **Settings › Plugins › Marketplace** → search **LeetCode Runner**
- Or install the `.oiplugin` from [Releases](https://github.com/xuhuafeifei/leetcode-runner-rust/releases)

## Build

```sh
cargo build --release --target wasm32-wasip2
cp target/wasm32-wasip2/release/openidea_plugin_fgbg_leetcode_runner.wasm dist/plugin.wasm
openidea-plugin pack . --key fgbg.key --publisher fgbg
```

Requires `openidea-plugin` and the Rust `wasm32-wasip2` target.

## License

Apache-2.0
