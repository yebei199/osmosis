# release —— 发一版,再推到所有设备

两条命令,先后跑:

| 命令 | 做什么 |
|---|---|
| `just release <tag>` | 编桌面安装包和签名 APK,一起发到 GitHub Release |
| `just rollout [tag]` | 把 APK 装到用户的设备、抬 nixos_config、打印镜像引用 |

服务端镜像不在这里:推 `v*` tag 后由 CI 编、由 flux 部署,见
[`docs/note/server-image-release.md`](../docs/note/server-image-release.md)。

## 发桌面安装包和 APK

```sh
git push origin v0.7.0          # 先推 tag,并写好 release/v0.7.0.md
just release v0.7.0
just release-build v0.7.0       # 只编桌面包不发,产物在 dist/release/v0.7.0/
```

在 pc3 上跑,为什么见 [ADR 0048](../docs/adr/0048-desktop-packages-are-built-on-our-own-machine.md)。断在哪都可以原样重跑:

1. **核对**。tag 在远端、那个提交里 `Cargo.toml` 的版本与 tag 一致、当前 gh 账号能写仓库、说明文件存在。
   源码按提交取到 `~/.cache/osmosis-release-desktop`,主检出里没提交的改动进不去。
2. **编译**。[`Dockerfile`](Dockerfile) 的容器,经 `heavy-run` 排队。内存、CPU、时长的上限和依据在
   [`limits.ts`](limits.ts)。cargo 的下载和 target 留在 `osmosis-release-cargo`、`osmosis-release-target` 两个卷里,
   怀疑缓存有问题就 `docker volume rm` 掉它们再来。同一提交、同样配方编好过的直接沿用。
   听拍子的权重(`crates/audio/beat-model.sha256` 钉住的那份)从 `beat-model` 这个 Release 下到
   `~/.cache/osmosis-beat-model/`,核对哈希后挂进容器。那个 Release 不是一版软件,建的时候要带 `--latest=false`。
3. **校验、压缩**。烘的是线上地址、编进了 MCP、嵌了元素调试信息、编进了听拍子的权重,少一样就停。
4. **安卓**。在同一台机器用 [remote-build.sh](remote-build.sh) 编同一提交的 APK,核对签名,单独生成校验文件。
   签名密钥见下文。安卓构建或验签失败就停,重跑时可沿用桌面产物。
5. **发布**。建草稿,只传缺的和对不上的资产,从 GitHub 读回桌面四份与安卓两份资产的哈希核对,最后才公开。已公开且一致就什么都不做;
   已公开但对不上就报错,不覆盖。说明是 `release/<tag>.md` 的正文,脚本在后面补比较链接和服务端镜像的 digest。
   镜像还没编好就等,最多 30 分钟,等不到就写明缺席,照发。
6. **汇总**。用时、内存峰值、各资产的哈希、镜像 digest。

退出码 75 是另一个 `just release` 还在跑。它要用到全局装的 `heavy-run` 与 `container-lease`(都来自 nixos_config)。

资产名是对外约定,nixos_config 与 `rollout` 都照它取,不要改:`osmosis-desktop-x86_64-linux.zst`(`zstd -19`)、
`io.github.osmosis.desktop`、`io.github.osmosis.svg`、`sha256sums.txt`。

回归检查:[`test/release.ts`](../test/release.ts)。

## 推到各设备

```sh
just rollout            # 最新的 release
just rollout v0.1.15    # 指定 tag
```

**不管的**:打 tag、发布安装包(`just release`)与镜像(CI 管)、部署桌面(推上 nixos_config 后各主机自动追平)、
改 infra 仓库(flux 自动升)。

### 四步

每步独立,某步失败只进结尾汇总,不拦后面的;有失败时退出码非零。

1. **APK**。Release 上已有本版 APK 就下载并校验,旧版缺 APK 时 ssh 到 `ROLLOUT_BUILD_HOST`(默认
   pc3)跑 [`remote-build.sh`](remote-build.sh):在 `~/.cache/osmosis-release` 的专用 clone
   里 checkout 这个 tag、编 release APK(烘 `api_base`)、`scp` 取回。签名证书对不上约定值
   就停,不上传、不装机。通过后 `gh release upload` 补两份资产(不 recreate release)。
2. **设备**。`adb devices` 里型号在 `rollout_models` 名单上的逐台 `adb install -r`,
   装完从设备读回 `base.apk` 的 sha256 与资产比对。名单外的设备(开发机)不碰;名单上
   不在线的跳过并在汇总里列出。设了 `ROLLOUT_ADB_HOSTS`(IP 空格分隔)时,先对不在线的
   主机 `nmap` 扫 adb 端口逐个 `adb connect`。**只装 release、只 `-r` 覆盖,从不卸载、
   不清数据。**
3. **nixos_config**(`NIXOS_CONFIG`,默认 `~/nixos_config`)。工作树不干净就不动。
   `pull --ff-only` 后,三个桌面资产(`osmosis-desktop-x86_64-linux.zst`、
   `io.github.osmosis.desktop`、`io.github.osmosis.svg`)的哈希取自 `sha256sums.txt`,
   逐个 `nix store prefetch-file` 实取核对,全对才改 `home/features/desktop/osmosis.nix` 的
   `version` 与哈希,提交并推送。已是本版就不提交。
4. **服务端镜像**。打印 `ghcr.io/yebei199/osmosis-server:<ver>@sha256:<index digest>`,
   并核对 index 里有 arm64。

## 签名

release APK 用的是 gradle 的 debug 构建类型,签名密钥是 pc1 当初的
`~/.android/debug.keystore`(#127 评论)。换一把 key 签出来的包覆盖安装会
`INSTALL_FAILED_UPDATE_INCOMPATIBLE`,只能卸载 —— 用户会掉登录。所以:

- 构建机上这把 key 放在 `~/.config/osmosis/release.keystore`(chmod 600,**不进版本库、
  不进 issue 与提交信息**)。`remote-build.sh` 经 `ORG_GRADLE_PROJECT_android.injected.signing.*`
  把它交给 gradle,任何 tag 都生效,不依赖该 tag 的 gradle 配置。缺这个文件就拒绝构建。
- 约定证书指纹写在 justfile 的 `release_cert_sha256`。`rollout` 对每个 APK(新编的、
  从 Release 下的)都用 apksigner 核一遍。
- 这把 key 丢了就再也签不出能覆盖安装的包。pc1、pc2、pc3 各有一份;另有一份 sops 加密的异地备份在
  nixos_config 的 `secrets/osmosis-release-keystore.yaml`,恢复命令写在那边 `secrets/README.md`。

## APK 资产约定(稳定,下载 APK 的一方照此找资产、验哈希)

每个 release 上有两份安卓资产,名字固定,`<ver>` 是不带 `v` 的版本号(tag `v0.1.15` → `0.1.15`):

| 资产 | 内容 |
|---|---|
| `osmosis-android-arm64-<ver>.apk` | arm64-v8a 的 release APK,连生产后端,证书指纹 = `release_cert_sha256` |
| `osmosis-android-arm64-<ver>.apk.sha256` | 一行 `sha256sum` 格式:`<64 位小写十六进制>  osmosis-android-arm64-<ver>.apk` |

- 校验文件单独一份,不并进 `sha256sums.txt`:后者由 `just release` 生成,补 APK 时改它就得 `--clobber`
  一个已发布的资产。两份 APK 资产上传后同样不再覆盖。
- APK 内的 `versionName` = workspace 版本(同 `<ver>`),`versionCode` = `major*1000000 +
  minor*1000 + patch`(0.1.15 → 1015),由 `cargo xtask android` 传给 gradle。v0.1.14 及以前
  的 APK 里仍是 `0.1.0` / `1`。
- 找「最新版」用 GitHub 的 latest release;旧版可能没补上 APK,
  消费方要容忍资产缺席。
- 应用内升级(`crates/api/src/update.rs`)不下 `.sha256` 文件,读的是 latest release JSON 里 APK
  资产自带的 `digest`(`sha256:<hex>`,GitHub 上传时自己算的):资产下载会跳到 GitHub 的资产 CDN,
  设备的网络上连不上,api.github.com 能通。两者内容一致,`.sha256` 文件留给人和 `rollout` 用。

## 配置

justfile 头部:`api_base`、`rollout_models`(设备型号)、`release_cert_sha256`。
环境变量覆盖:`ROLLOUT_BUILD_HOST`、`ROLLOUT_MODELS`、`ROLLOUT_ADB_HOSTS`、`NIXOS_CONFIG`、
`ROLLOUT_DIR`(产物落点,默认 `dist/rollout`)。

回归检查:[`test/rollout.sh`](../test/rollout.sh),假的 gh / ssh / adb / nix / docker
顶在 PATH 前面,几秒跑完。改了这里就跑一遍。
