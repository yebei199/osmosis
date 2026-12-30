# audio

音频播放能力层:把一条直链变成声音,并吸收各端音频后端的差异(linux 走 alsa、
android 走 AAudio、web 将来走 WebAudio)。与 `api`、`render3d` 平行,`app-core`
不认识本 crate,由 `ui` 注入。边界:只管声音的取得、解码、播出与派生数据
(可视化频谱),不碰 UI、不碰网络协议的形状。

## 文件

- `src/lib.rs`:crate 门面。`load` 把直链变成边下边播的流(内部自带多线程
  tokio runtime,解码的阻塞读与下载必须同 runtime 不同线程);`decode` 是
  纯解码入口,测试与生产走同一条路径;`Player` 持有音频设备并承担播出,
  它的 `play` 是可视化分析器的统一挖点。起播前按
  `PREFETCH_BYTES` 攒一段,让开头那几秒不必指望网络准时(它同时是**切歌的
  等待时间**,不能往大了调);曲中掉速由 `stream_source::buffered` 兜住,
  彻底不来数据则由重连计数放弃并置 `StreamHealth`(见 `docs/adr/0013`)。
  `decode` 收 `byte_len` 并从 `Content-Length` 传入:rodio 默认
  `is_seekable: false` / `byte_len: None`,symphonia 因此把流当只进不退,
  **回跳一律失败而前跳照常** —— 同一首歌两种结果。长度也是 MP3/Vorbis 算总时长
  的前提。`Player::seek` 的 `Err` 是确定的失败,`Ok` 不代表跳成了(见下条)。
- `src/range_stream.rs`:一条永远用 range 续传的 HTTP 流。stream-download 的
  重连在服务端没声明 `Accept-Ranges` 时会**从第 0 字节重拉整首歌**,而那些字节
  接着写在当前写位置上 —— 歌放到中段就又是一遍开头。这里把那个选择去掉:
  重连一律带 Range(真机日志证据见模块头)。
- `src/stream_client.rs`:给 stream-download 的 HTTP 客户端,reqwest 0.12 +
  rustls-tls,与 crates/api 同一条栈。不用它自带的 reqwest 0.13:那条的 rustls
  强制 rustls-platform-verifier,安卓要 JNI 胶水才能验证书。
- `src/open_timing.rs`:开一条流的分段计时 —— DNS、TCP+TLS、首字节、攒够预读、解码器建好，
  每开一次记一行 `stream:`(写法同 `api:` 那行)。握手两段靠 task-local 认领：复用池里的连接
  时两段都不出现，这就是冷热连接的判据(#137 ⑥)。
- `src/cdn_dns.rs`:启动后在后台解析网易云那几台 CDN 主机,并按 TTL 的一半定期重解,
  让开流时的 getaddrinfo 总命中系统缓存(#139)。只暖系统 resolver,不在进程里存地址。
- `src/pcm.rs`:`normalize` 把任意源统一成 48kHz 立体声,`Tee` 把播放中的采样
  原样传下去、复制一份进有界支路(给频谱)。同播的 Opus 编解码原先也在这里,
  随同播一起删了(#137)。`uniform.rs` 管声道、中途换格式、跳转与曲尾,`resampler.rs` 用 rubato
  变率:带低通,21kHz 以内不衰减、不混进假音,滤波器的延迟已经扣掉,位置与来源对得上。
  不用 rodio 自带的:那是线性插值,10kHz 就低 1.5dB,还带 -23dB 的假音。
- `src/spectrum.rs`:播放页可视化的数据源。接 `Tee` 支路收 PCM,折单声道进
  环形缓冲,rustfft 2048 点 FFT 加快起慢落包络,产出 Shadertoy 音频纹理布局
  (512 频谱 + 512 波形,u8 两行)的 `VizFrame`。只产数据,不碰 GPU。
- `src/survey.rs`:整首下完(`StreamHealth::whole_file`,下完时自己会醒)之后通读一遍。另起一个最低优先级的线程
  从头解码,一遍解码同时喂给响度与节奏,不留 PCM。响度先交;节奏听满 30 秒就交第一版,之后每 30 秒一版,直到整首。
  只有「在放」「下一首」两个位子,同一时刻只读一首,在放的永远先读;下一首开始放时,读到哪就从哪接着读。
  读到哪、读出了什么只记在这里,界面用 `Surveyor::found` 来问;同一份音频坐两个位子也只听一遍。
- `src/rhythm/saved.rs`:整首读完的存进磁盘,一首一份,最多 2048 份、8 MB,最久没用的先删。抬头记着音频的字节数、
  模型与算法的版本,对不上就重听。改了梅尔谱、挑拍点、修小节或响度的算法,要给里面的 `ALGORITHM` 加一。
- `src/disk.rs`:有上限的缓存目录怎么腾地方,歌曲缓存与上面那份共用。
- `src/loudness.rs`:整首歌各处有多响,播放条上那排网点波形的数据(`docs/adr/0050`),240 份。
- `src/rhythm.rs`:整首歌的小节:从哪到哪、几拍、多少分贝;没有稳定拍子的地方如实说没有。
  `resampler.rs`、`mel.rs` 做出模型训练时的那种对数梅尔谱,`model.rs` 一段 30 秒地跑模型,`peaks.rs` 挑拍点,
  `grid.rs` 把漏听、多听的首拍修成一排小节。超过 15 分钟的歌不听。
- `src/stream_source.rs`:`ChannelSource` 与 `buffered`。前者把一条采样通道
  包装成 rodio 源,没数据时给静音而不是结束 —— 断流等于无声,不等于播完。
  后者把本机播放的解码挪到自己的线程上,
  隔着有界通道喂前者:rodio 在声卡回调里直接要采样,不隔这一层的话,
  流式解码器一次阻塞读就是一次设备欠载。缓冲还顺带把断流藏住几秒 ——
  流放弃之后存货照放,用户先听完那几秒才知道出事(`docs/adr/0013`)。
  **跳转也归这一层**:能跳的解码器在通道的这一头,rodio 手里只有另一头那条
  通道,所以跳转请求转给解码线程执行。同步源在送声线程上调的 `Feed::seek`
  送出请求就回来、一点不等(#192):那是实时线程,等别的线程就是卡顿。不在回调里的
  `ChannelSource::try_seek`(起播前定位)才等一个**有界的**裁决(10ms)。跳不动的失败都是快失败,落在窗口内如实返回
  `Err`,于是 rodio 的位置计数器不动、进度条不说谎;真在取字节的走超时分支乐观
  放行,结论留在 `SeekState` 上等界面来取。取舍见 `docs/adr/0019`。请求带着一条
  **新通道**,旧通道里那 5 秒采样因此整条作废,不必约定「丢到哪一个为止」。
  落点自己解不开的(mp3 的比特池要用前一帧留下的字节)往前挪一秒重试一次,
  成了就向前解码丢弃回目标点 —— 位置照旧诚实,那一秒解码顺带填满比特池。
- `tests/`:联机测试(`--ignored`),自己打 axum 后端拿真实直链验证整条
  下载解码链。不走 `api` crate,免得两个平行能力层串成依赖链。

## 听拍子的模型

[Beat This!](https://github.com/CPJKU/beat_this) 的 small0,代码与权重都是 MIT(全文在 `MODEL-LICENSE`),
转成半精度 ONNX,4.3 MB。它原配的另一种后处理(madmom 的 DBN)不许商用,没有用。

权重不进仓库,`beat-model.sha256` 钉住它的哈希与文件名。编译时把路径放进环境变量 `OSMOSIS_BEAT_MODEL`,
`build.rs` 核对哈希后编进库里;不给这个变量也编得过,只是没有节奏。桌面安装包由 `release/beat-model.ts` 备好;
安卓包还没接上。

时间注意力是逐个头拆开导出的:照原样一次算,单这一步就要 288 MB,拆开是 9 MB。换权重时别把它合回去。
