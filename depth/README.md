# depth

`osmosis-depth <模型.onnx>`:stdin 进一张图(JPEG、PNG、WebP),stdout 出它的远近图,518×518 的 8 位灰度 PNG,
255 最近。服务端的 `GET /covers/depth` 每算一张起它一次,算完就退(`docs/adr/0049`)。

- `picture.rs`:解码、压成 518×518、归一化。宽或高超过 2048 的只看文件头就拒。
- `model.rs`:用 tract 跑模型,两条线程。
- `relief.rs`:输出拉满 0 到 255,编成 PNG。

退出码:65 是图不对,别的非零是自己出错。服务端按它分 404 与 5xx,改了要两边一起改
(`server/src/routes/covers/engine.rs`)。

不负责取图、存图、排队,也不给自己设时限和内存上限,那些都归服务端。

## 模型

Depth Anything V2 Small,Apache-2.0(全文在 `MODEL-LICENSE`),fp32 的 ONNX,99 MB,不进仓库。
地址与 sha256 写在 `server/Dockerfile`。本机要跑就照那里下载一份,再:

```
cargo build --release -p osmosis-depth
target/release/osmosis-depth model.onnx < cover.jpg > depth.png
```

起它时带上 `engine.rs` 里那三个 `MALLOC_*` 环境变量,峰值从约 300 MiB 降到约 225 MiB。
