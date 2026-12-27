# 服务端镜像:发版到部署

推 `v*` tag 之后不用人动手,线上自己升上去:

1. `.github/workflows/release.yml` 编 arm64 镜像,推到 `ghcr.io/yebei199/osmosis-server`,
   标签是版本号(不带 `v`)和 `sha-<提交>`。digest 留在这次 run 的 artifact `server-image-digest` 里。
2. 集群里的 flux 每分钟看一次 ghcr,取版本号最大的正式版,把「标签 + digest」写回 infra 仓库的
   `apps/music/k8s/osmosis/osmosis.yaml` 并部署。规则在 infra 的 `apps/flux/k8s/osmosis-images.yaml`:
   只认 `主.次.修` 形式的标签,`dispatch` 和 `sha-…` 不会被部署。
3. 确认线上:`/health` 返回 200,infra 里那一行的 digest 与 Release 说明里的一致。

镜像一推上去就会部署,不等桌面安装包。所以服务端的改动要能让上一版的客户端继续用。

## digest 写在哪

`just release` 发桌面安装包时,按提交找到第 1 步那次 run,等它结束,把 digest 抄进 Release 说明。
镜像构建失败,或等 30 分钟还没好,说明里写明缺席,桌面照发。digest 只供人核对,部署不读它。

从 artifact 取而不直接查 ghcr:包是私有的,本机的 gh 登录没有 `read:packages`。

## 为什么镜像还在 GitHub 上编

推 ghcr 要 `write:packages`,本机没有这个权限。桌面安装包已经改在自己的机器上编,见
[ADR 0048](../adr/0048-desktop-packages-are-built-on-our-own-machine.md)。

从前是手工在本机 `docker buildx build` 再推:2026-09-19 一天跑了四次,一次因为磁盘打满让
`docker inspect` 回空,空 digest 被钉进了 infra(#101)。

## 不打 tag 试编

手动触发 workflow_dispatch 会照常构建并推送,标签用 `dispatch` 占位,不留 digest,也不会被部署。
